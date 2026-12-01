// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;
use std::rc;

use objc2::AnyThread;
use objc2::DefinedClass;
use objc2::MainThreadOnly;
use objc2::rc as objc_rc;
use objc2::runtime;
use objc2_app_kit as app;
use objc2_app_kit::NSAccessibility;
use objc2_app_kit::NSObjectNSAccessibility;
use objc2_foundation as ns;

use super::tree;

objc2::define_class!(
    #[unsafe(super(app::NSView))]
    #[name = "CorsicaFormView"]
    #[ivars = rc::Weak<tree::NativeState>]
    pub struct FormView;

    impl FormView {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }

        #[unsafe(method_id(accessibilityChildren))]
        fn children(&self) -> objc_rc::Retained<ns::NSArray> { self.ordered_children() }

        #[unsafe(method_id(accessibilityChildrenInNavigationOrder))]
        fn navigation_order(&self) -> objc_rc::Retained<ns::NSArray> { self.ordered_children() }

        #[unsafe(method_id(accessibilityFocusedUIElement))]
        fn focused_element(&self) -> Option<objc_rc::Retained<runtime::AnyObject>> {
            self.mounted_state().and_then(|state| state.accessible_focus())
        }

        #[unsafe(method_id(accessibilityHitTest:))]
        fn hit_test(&self, screen: ns::NSPoint) -> Option<objc_rc::Retained<runtime::AnyObject>> {
            self.mounted_state().and_then(|state| state.hit_screen_point(screen))
        }
    }
);

impl FormView {
    pub fn new(
        frame: ns::NSRect,
        state: rc::Weak<tree::NativeState>,
        mtm: objc2::MainThreadMarker,
    ) -> objc_rc::Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(state);
        // SAFETY: This is NSView's designated initializer for our NSView subclass.
        let view: objc_rc::Retained<Self> = unsafe { objc2::msg_send![super(this), initWithFrame: frame] };
        view.setAccessibilityElement(true);
        // SAFETY: NSAccessibilityGroupRole is an AppKit static constant string.
        view.setAccessibilityRole(Some(unsafe { app::NSAccessibilityGroupRole }));
        view.setAutoresizingMask(
            app::NSAutoresizingMaskOptions::ViewWidthSizable | app::NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view
    }

    fn mounted_state(&self) -> Option<rc::Rc<tree::NativeState>> {
        self.ivars().upgrade().filter(|state| state.mounted.get())
    }

    fn ordered_children(&self) -> objc_rc::Retained<ns::NSArray> {
        self.mounted_state().and_then(|state| state.ordered_children()).unwrap_or_default()
    }
}

impl tree::NativeState {
    fn accessible_element(
        &self,
        id: usize,
        drawn_children: impl FnOnce() -> Option<objc_rc::Retained<ns::NSArray>>,
    ) -> Option<objc_rc::Retained<runtime::AnyObject>> {
        match self.leaves().get(id)? {
            tree::Leaf::Field(field) => field.accessible(),
            tree::Leaf::List(list) => list.accessible(),
            tree::Leaf::Drawn(_) => {
                let index = self.contributions.get()?.drawn_index(id)?;
                // Only query the adapter when a drawn leaf is requested, never to construct the form.
                let children = drawn_children()?;
                (index < children.count()).then(|| children.objectAtIndex(index))
            }
        }
    }

    fn ordered_children(&self) -> Option<objc_rc::Retained<ns::NSArray>> {
        let leaves = self.leaves.get()?;
        let children: objc_rc::Retained<ns::NSMutableArray> =
            ns::NSMutableArray::initWithCapacity(ns::NSMutableArray::alloc(), leaves.len());
        let drawn = cell::OnceCell::new();
        for id in 0..leaves.len() {
            if let Some(element) =
                self.accessible_element(id, || drawn.get_or_init(|| self.canvas.accessibilityChildren()).clone())
            {
                children.addObject(&element);
            }
        }
        Some(children.into_super())
    }

    fn accessible_focus(&self) -> Option<objc_rc::Retained<runtime::AnyObject>> {
        // Use the accepted first responder: the adapter's focus may still await a flush.
        let target = self.focused_target()?;
        let element = self.accessible_element(target.id, || self.canvas.accessibilityChildren())?;
        if let Some(option) = target.option {
            // SAFETY: AccessKit's radio-group accessibility object responds to accessibilityChildren
            // and returns an optional NSArray of its radio-button child elements on the main thread.
            let children: Option<objc_rc::Retained<ns::NSArray>> =
                unsafe { objc2::msg_send![&*element, accessibilityChildren] };
            return children.and_then(|children| (option < children.count()).then(|| children.objectAtIndex(option)));
        }
        Some(element)
    }

    fn hit_screen_point(&self, screen: ns::NSPoint) -> Option<objc_rc::Retained<runtime::AnyObject>> {
        let in_window = self.parent.window()?.convertPointFromScreen(screen);
        let contains_point = |view: &app::NSView| {
            let local = view.convertPoint_fromView(in_window, None);
            ns::NSMouseInRect(local, view.bounds(), view.isFlipped())
        };
        for leaf in self.leaves.get()?.iter().rev() {
            let Some(view) = leaf.view() else { continue };
            if contains_point(view) {
                return match leaf {
                    tree::Leaf::List(list) => view.accessibilityHitTest(screen).or_else(|| list.accessible()),
                    tree::Leaf::Field(field) => field.accessible(),
                    _ => unreachable!("drawn leaves have no separate view"),
                };
            }
        }
        if contains_point(&self.canvas) { self.canvas.accessibilityHitTest(screen) } else { None }
    }
}
