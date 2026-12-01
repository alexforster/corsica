// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;
use std::ptr;
use std::rc;

use objc2::DefinedClass;
use objc2::MainThreadOnly;
use objc2::msg_send;
use objc2::rc as objc_rc;
use objc2::runtime;
use objc2_app_kit as app;
use objc2_foundation as ns;

use super::tree;

const VK_TAB: u16 = 48;
const VK_LEFT_ARROW: u16 = 123;
const VK_RIGHT_ARROW: u16 = 124;
const VK_DOWN_ARROW: u16 = 125;
const VK_UP_ARROW: u16 = 126;

pub struct CanvasIvars {
    state: rc::Weak<tree::NativeState>,
    tracking_pointer: cell::Cell<bool>,
    tracking_space: cell::Cell<bool>,
    appearance_changed: cell::Cell<bool>,
}

objc2::define_class!(
    // SAFETY: NSView is subclassable; the canvas and its ivars are confined to the main thread.
    #[unsafe(super(app::NSView))]
    #[name = "CSCanvas"]
    #[ivars = CanvasIvars]
    pub struct Canvas;

    impl Canvas {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool { true }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidChangeEffectiveAppearance] };
            self.mark_appearance_changed();
        }

        #[unsafe(method(corsicaDisplayOptionsChanged:))]
        fn display_options_changed(&self, _notification: &ns::NSNotification) {
            self.mark_appearance_changed();
        }

        // The canvas isn't a focus stop of its own. NativeState::focus selects a
        // drawn leaf before asking the window to make its canvas first responder.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            self.state().is_some_and(|state| state.has_drawn_focus())
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&app::NSEvent>) -> bool { true }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool { false }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: ns::NSSize) {
            let changed = self.frame().size != size;
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            if changed {
                self.send(tree::Input::Refresh);
            }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            let accepted = self.acceptsFirstResponder() && unsafe { msg_send![super(self), becomeFirstResponder] };
            if accepted {
                self.send(tree::Input::Refresh);
            }
            accepted
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            let accepted = unsafe { msg_send![super(self), resignFirstResponder] };
            if accepted {
                self.lose_focus();
            }
            accepted
        }

        #[unsafe(method(insertTab:))]
        fn insert_tab(&self, _sender: Option<&runtime::AnyObject>) {
            self.traverse(tree::FocusDirection::Forward);
        }

        #[unsafe(method(insertBacktab:))]
        fn insert_backtab(&self, _sender: Option<&runtime::AnyObject>) {
            self.traverse(tree::FocusDirection::Backward);
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &app::NSEvent) {
            let modifiers = event.modifierFlags();
            if !modifiers.intersects(
                app::NSEventModifierFlags::Command
                    | app::NSEventModifierFlags::Option
                    | app::NSEventModifierFlags::Control,
            ) {
                match event.keyCode() {
                    VK_TAB => {
                        let direction = if modifiers.contains(app::NSEventModifierFlags::Shift) {
                            tree::FocusDirection::Backward
                        } else {
                            tree::FocusDirection::Forward
                        };
                        self.traverse(direction);
                        return;
                    }
                    VK_LEFT_ARROW | VK_UP_ARROW
                        if self.state().is_some_and(|state| state.step_radio(tree::FocusDirection::Backward)) =>
                    {
                        return;
                    }
                    VK_RIGHT_ARROW | VK_DOWN_ARROW
                        if self.state().is_some_and(|state| state.step_radio(tree::FocusDirection::Forward)) =>
                    {
                        return;
                    }
                    _ => {}
                }
                if self.space_down(event) {
                    return;
                }
            }
            unsafe { msg_send![super(self), keyDown: event] }
        }

        #[unsafe(method(keyUp:))]
        fn key_up(&self, event: &app::NSEvent) {
            if self.ivars().tracking_space.get() && self.space_up(event) {
                return;
            }
            unsafe { msg_send![super(self), keyUp: event] }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &app::NSEvent) {
            self.pointer(event, tree::PointerPhase::Down);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &app::NSEvent) {
            if self.ivars().tracking_pointer.get() {
                self.pointer(event, tree::PointerPhase::Move);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &app::NSEvent) {
            if self.ivars().tracking_pointer.replace(false) {
                self.pointer(event, tree::PointerPhase::Up);
            }
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&runtime::AnyObject>) {
            self.cancel_tracking();
        }

        #[unsafe(method(viewWillMoveToWindow:))]
        fn view_will_move_to_window(&self, next: Option<&app::NSWindow>) {
            if let Some(current) = self.window()
                && !next.is_some_and(|next| ptr::eq(next, &*current))
            {
                self.lose_focus();
            }
            unsafe { msg_send![super(self), viewWillMoveToWindow: next] }
        }

        #[unsafe(method(corsicaWindowLostCapture:))]
        fn window_lost_capture(&self, _notification: &ns::NSNotification) {
            // Losing key status cancels gestures but preserves the window's first responder.
            self.cancel_tracking();
        }
    }
);

impl Canvas {
    pub fn new(
        mtm: ns::MainThreadMarker,
        state: rc::Weak<tree::NativeState>,
        frame: ns::NSRect,
    ) -> objc_rc::Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(CanvasIvars {
            state,
            tracking_pointer: cell::Cell::new(false),
            tracking_space: cell::Cell::new(false),
            appearance_changed: cell::Cell::new(false),
        });
        // SAFETY: NSView's designated initializer accepts an NSRect and returns the initialized view.
        let canvas: objc_rc::Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        canvas.setAutoresizingMask(
            app::NSAutoresizingMaskOptions::ViewWidthSizable | app::NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        canvas
    }

    /// Report and clear whether the view observed an effective appearance or display-options change.
    pub fn take_appearance_change(&self) -> bool {
        self.ivars().appearance_changed.replace(false)
    }

    /// Register window/application deactivation and workspace accessibility display-option observers.
    /// Call once after attaching this view to a window, and pair with `stop_observing` before drop.
    pub fn start_observing(&self) {
        let center = ns::NSNotificationCenter::defaultCenter();
        let application = app::NSApplication::sharedApplication(self.mtm());
        let lost_capture = objc2::sel!(corsicaWindowLostCapture:);
        // SAFETY: The selector above takes one NSNotification. These AppKit notifications
        // are delivered on the main thread by the indicated window and application.
        unsafe {
            if let Some(window) = self.window() {
                center.addObserver_selector_name_object(
                    self,
                    lost_capture,
                    Some(app::NSWindowDidResignKeyNotification),
                    Some(&window),
                );
            }
            center.addObserver_selector_name_object(
                self,
                lost_capture,
                Some(app::NSApplicationDidResignActiveNotification),
                Some(&application),
            );
            app::NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(
                self,
                objc2::sel!(corsicaDisplayOptionsChanged:),
                Some(app::NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
            );
        }
    }

    /// Unregister all notification observers installed by `start_observing`.
    pub fn stop_observing(&self) {
        let center = ns::NSNotificationCenter::defaultCenter();
        // SAFETY: Remove just our notifications, not any installed on the same view by AppKit.
        unsafe {
            center.removeObserver_name_object(self, Some(app::NSWindowDidResignKeyNotification), None);
            center.removeObserver_name_object(self, Some(app::NSApplicationDidResignActiveNotification), None);
            app::NSWorkspace::sharedWorkspace().notificationCenter().removeObserver_name_object(
                self,
                Some(app::NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
            );
        }
    }

    /// Cancel any active pointer or spacebar gesture and notify the interaction state if one was active.
    pub fn cancel_tracking(&self) {
        let pointer = self.ivars().tracking_pointer.replace(false);
        let space = self.ivars().tracking_space.replace(false);
        if pointer || space {
            self.send(tree::Input::CancelGesture);
        }
    }

    fn state(&self) -> Option<rc::Rc<tree::NativeState>> {
        self.ivars().state.upgrade()
    }

    fn mark_appearance_changed(&self) {
        self.ivars().appearance_changed.set(true);
        self.send(tree::Input::Refresh);
    }

    fn lose_focus(&self) {
        if let Some(state) = self.state() {
            state.clear_drawn_focus();
            self.cancel_tracking();
            state.send(tree::Input::Refresh);
        }
    }

    fn send(&self, input: tree::Input) {
        if let Some(state) = self.state() {
            state.send(input);
        }
    }

    fn traverse(&self, direction: tree::FocusDirection) {
        if let Some(state) = self.state() {
            state.traverse(direction);
        }
    }

    fn space_down(&self, event: &app::NSEvent) -> bool {
        self.handle_space(event, true)
    }

    fn space_up(&self, event: &app::NSEvent) -> bool {
        self.handle_space(event, false)
    }

    fn handle_space(&self, event: &app::NSEvent, down: bool) -> bool {
        if !event.charactersIgnoringModifiers().is_some_and(|text| text.isEqualToString(ns::ns_string!(" "))) {
            return false;
        }
        let Some(state) = self.state() else { return false };
        let Some(action) = state.focused_drawn_activation() else { return false };
        self.ivars().tracking_space.set(down);
        state.send(tree::Input::Space { action, down, repeat: event.isARepeat() });
        true
    }

    fn pointer(&self, event: &app::NSEvent, phase: tree::PointerPhase) {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let Some(state) = self.state() else { return };
        let hit = if phase == tree::PointerPhase::Down {
            // Focus changes cancel any previous tracking, so arm tracking for this press afterward.
            let hit = state.handle_pointer_down(point.x as f32, point.y as f32);
            self.ivars().tracking_pointer.set(true);
            hit
        } else {
            state.target_at(point.x as f32, point.y as f32).and_then(|target| state.activation(target))
        };
        state.send(tree::Input::Pointer { phase, hit });
    }
}
