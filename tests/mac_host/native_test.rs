// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::ptr;

use objc2::MainThreadOnly;
use objc2::ProtocolType;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::runtime::ProtocolObject;
use objc2::sel;
use objc2_app_kit as app;
use objc2_app_kit::NSAccessibility;
use objc2_app_kit::NSAppearanceCustomization;
use objc2_app_kit::NSObjectNSAccessibility;
use objc2_app_kit::NSStandardKeyBindingResponding;
use objc2_app_kit::NSTextInputClient;
use objc2_foundation as ns;
use objc2_foundation::NSObjectProtocol;

use crate::form;
use crate::pal::macos::native::Native;
use crate::pal::macos::native::PointerPhase;

#[derive(Debug)]
pub(crate) struct AxElement {
    pub(crate) object: Retained<AnyObject>,
    pub(crate) role: String,
    pub(crate) label: String,
    pub(crate) value: String,
    pub(crate) enabled: bool,
}

impl AxElement {
    pub(crate) fn children(&self) -> Vec<Self> {
        Self::accessible(self.object.clone()).accessibilityChildren().into_iter().flatten().map(Self::observe).collect()
    }

    pub(crate) fn press(&self) -> bool {
        let child = Self::accessible(self.object.clone());
        child.respondsToSelector(sel!(accessibilityPerformPress)) && child.accessibilityPerformPress()
    }

    fn accessible(object: Retained<AnyObject>) -> Retained<ProtocolObject<dyn NSAccessibility>> {
        // AppKit types accessibilityChildren as an unparameterized NSArray. The native field
        // and AccessKit's elements both implement NSAccessibility, regardless of their class.
        let protocol = <dyn NSAccessibility>::protocol().expect("AppKit registers NSAccessibility");
        let element = object.downcast_ref::<ns::NSObject>().expect("expected an AppKit accessibility object");
        assert!(element.conformsToProtocol(protocol), "child does not conform to NSAccessibility: {object:?}");
        // SAFETY: The original object just confirmed this protocol conformance.
        unsafe { Retained::cast_unchecked(object) }
    }

    fn observe(object: Retained<AnyObject>) -> Self {
        let child = Self::accessible(object);
        let role = child.accessibilityRole().map(|role| role.to_string()).unwrap_or_default();
        let label = if child.respondsToSelector(sel!(accessibilityLabel)) { child.accessibilityLabel() } else { None };
        let label = match label {
            Some(label) if !label.is_empty() => Some(label),
            _ if child.respondsToSelector(sel!(accessibilityTitle)) => child.accessibilityTitle(),
            _ => None,
        };
        let value = if child.respondsToSelector(sel!(accessibilityValue)) { child.accessibilityValue() } else { None };
        let value = value.map(|value| {
            let value = value.downcast_ref::<ns::NSObject>().expect("expected a Foundation accessibility value");
            value.description().downcast::<ns::NSString>().expect("NSObject descriptions are strings").to_string()
        });
        let enabled = !child.respondsToSelector(sel!(isAccessibilityEnabled)) || child.isAccessibilityEnabled();
        Self {
            object: child.into(),
            role,
            label: label.map(|label| label.to_string()).unwrap_or_default(),
            value: value.unwrap_or_default(),
            enabled,
        }
    }
}

impl Native {
    fn probe_window(&self) -> Retained<app::NSWindow> {
        self.canvas().window().expect("the native probe needs a mounted window")
    }

    pub(super) fn form_view(&self) -> Retained<app::NSView> {
        // Native owns this form view for the lifetime of the mounted canvas.
        unsafe { self.canvas().superview() }.expect("canvas is attached to the form")
    }

    pub(super) fn focused(&self) -> Option<usize> {
        self.focused_target().map(|target| target.id)
    }

    fn text_field(&self, ordinal: usize) -> Retained<app::NSTextField> {
        self.form_view()
            .subviews()
            .iter()
            .filter_map(|view| view.downcast::<app::NSTextField>().ok())
            .nth(ordinal)
            .expect("expected a native text field")
    }

    pub(super) fn textbox_frame(&self, ordinal: usize) -> ns::NSRect {
        self.text_field(ordinal).frame()
    }

    pub(crate) fn content_minimum(&self) -> [f32; 2] {
        let size = self.probe_window().contentMinSize();
        [size.width as f32, size.height as f32]
    }

    pub(crate) fn set_window_appearance(&self, name: &app::NSAppearanceName) {
        let appearance = app::NSAppearance::appearanceNamed(name).expect("test appearance is available");
        self.probe_window().setAppearance(Some(&appearance));
    }

    pub(super) fn scroll_view(&self) -> Retained<app::NSScrollView> {
        self.form_view().subviews().iter().find_map(|view| view.downcast().ok()).expect("expected a native list")
    }

    // Deliver real events to this particular responder. Never post to the application
    // event queue, activate the application, or send input to the desktop.
    pub(crate) fn pointer(&self, phase: PointerPhase, x: f32, y: f32) {
        let view = self.canvas();
        let mouse_event = |kind| {
            let point = view.convertPoint_toView(ns::NSPoint::new(x.into(), y.into()), None);
            app::NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, point, app::NSEventModifierFlags::empty(), 0., self.probe_window().windowNumber(), None, 0, 1, 1.,
            ).expect("AppKit could not create a local mouse event")
        };
        match phase {
            PointerPhase::Down => view.mouseDown(&mouse_event(app::NSEventType::LeftMouseDown)),
            PointerPhase::Move => view.mouseDragged(&mouse_event(app::NSEventType::LeftMouseDragged)),
            PointerPhase::Up => view.mouseUp(&mouse_event(app::NSEventType::LeftMouseUp)),
        }
    }

    pub(crate) fn cancel_pointer(&self) {
        let view = self.canvas();
        // SAFETY: The canvas implements this standard responder action and accepts a nil sender.
        unsafe { view.cancelOperation(None) };
    }

    pub(crate) fn space(&self, down: bool, repeat: bool) {
        let kind = if down { app::NSEventType::KeyDown } else { app::NSEventType::KeyUp };
        let space = ns::ns_string!(" ");
        let event = app::NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind, ns::NSPoint::ZERO, app::NSEventModifierFlags::empty(), 0., self.probe_window().windowNumber(),
            None, space, space, repeat, 49, // kVK_Space
        ).expect("AppKit could not create a local key event");
        if down {
            self.canvas().keyDown(&event);
        } else {
            self.canvas().keyUp(&event);
        }
    }

    /// Send to this window only, leaving the desktop's active application and event queue alone.
    pub(crate) fn key(&self, code: u16, text: &str, shift: bool) {
        let window = self.probe_window();
        let text = ns::NSString::from_str(text);
        let flags = if shift { app::NSEventModifierFlags::Shift } else { app::NSEventModifierFlags::empty() };
        for kind in [app::NSEventType::KeyDown, app::NSEventType::KeyUp] {
            let event = app::NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind, ns::NSPoint::ZERO, flags, 0., window.windowNumber(), None, &text, &text, false, code,
            ).expect("AppKit could not create the local key event");
            window.sendEvent(&event);
        }
    }

    pub(crate) fn keyboard_navigation(&self) -> bool {
        app::NSApplication::sharedApplication(self.canvas().mtm()).isFullKeyboardAccessEnabled()
    }

    pub(crate) fn tab(&self, backwards: bool) {
        let responder = self.probe_window().firstResponder().expect("the window has no first responder");
        let is_responder = |candidate: &app::NSResponder| ptr::eq(&*responder, candidate);
        assert!(
            is_responder(self.canvas())
                || responder.downcast_ref::<app::NSTextView>().is_some_and(|editor| editor.isFieldEditor()),
            "no active field editor or canvas"
        );
        let command = if backwards { sel!(insertBacktab:) } else { sel!(insertTab:) };
        // SAFETY: Both selectors are standard one-argument commands on these responders.
        unsafe { NSStandardKeyBindingResponding::doCommandBySelector(&*responder, command) };
    }

    fn field_editor(&self, id: usize) -> Retained<app::NSTextView> {
        self.text_field(id)
            .currentEditor()
            .and_then(|e| e.downcast().ok())
            .unwrap_or_else(|| panic!("field {id} has no active editor"))
    }

    pub(crate) fn focused_editor(&self, id: usize) -> Retained<app::NSTextView> {
        let editor = self.field_editor(id);
        let candidate: &app::NSResponder = &editor;
        let first = self.probe_window().firstResponder();
        assert!(first.is_some_and(|first| ptr::eq(&*first, candidate)), "field {id}'s editor isn't first responder");
        editor
    }

    pub(crate) fn editor_replace(&self, id: usize, text: &str) {
        let editor = self.focused_editor(id);
        let all = ns::NSRange::new(0, editor.string().len_utf16());
        // SAFETY: NSTextInputClient accepts NSString and ranges in UTF-16 code units.
        unsafe { editor.insertText_replacementRange(&ns::NSString::from_str(text), all) };
    }

    pub(crate) fn editor_mark(&self, id: usize, text: &str) {
        let editor = self.focused_editor(id);
        let all = ns::NSRange::new(0, editor.string().len_utf16());
        let text = ns::NSString::from_str(text);
        let insertion = ns::NSRange::new(text.len_utf16(), 0);
        // SAFETY: The selection is within this NSString, and the replacement range covers the current text.
        unsafe { editor.setMarkedText_selectedRange_replacementRange(&text, insertion, all) };
    }

    pub(crate) fn editor_commit(&self, id: usize, text: &str) {
        let editor = self.focused_editor(id);
        assert!(editor.hasMarkedText(), "field {id} has no candidate to commit");
        // SAFETY: Replace the live marked range with a plain NSString.
        unsafe { editor.insertText_replacementRange(&ns::NSString::from_str(text), editor.markedRange()) };
    }

    pub(crate) fn editor_cancel(&self, id: usize) {
        let editor = self.focused_editor(id);
        assert!(editor.hasMarkedText(), "field {id} has no candidate to cancel");
        self.key(53, "\u{1b}", false);
    }

    pub(crate) fn editor_text(&self, id: usize) -> String {
        let field = self.text_field(id);
        field.currentEditor().map_or_else(|| field.stringValue(), |editor| editor.string()).to_string()
    }

    pub(crate) fn editor_has_mark(&self, id: usize) -> bool {
        self.text_field(id)
            .currentEditor()
            .and_then(|e| e.downcast::<app::NSTextView>().ok())
            .is_some_and(|e| e.hasMarkedText())
    }

    pub(crate) fn selection(&self, id: usize) -> (usize, usize) {
        let range = self.field_editor(id).selectedRange();
        (range.location, range.length)
    }

    pub(crate) fn set_selection(&self, id: usize, start: usize, len: usize) {
        let editor = self.field_editor(id);
        let available = editor.string().len_utf16();
        assert!(start <= available && len <= available - start, "selection outside field {id}");
        editor.setSelectedRange(ns::NSRange::new(start, len));
    }

    pub(crate) fn set_canvas_size(&self, [width, height]: [f32; 2]) {
        self.canvas().setFrameSize(ns::NSSize::new(width.into(), height.into()));
    }

    fn children(view: &app::NSView) -> Vec<AxElement> {
        view.accessibilityChildren().into_iter().flatten().map(AxElement::observe).collect()
    }

    /// Look up the mounted form by identity, starting at the window's actual AX children.
    pub(crate) fn window_form_children(&self) -> Vec<AxElement> {
        fn visit(
            children: &ns::NSArray,
            form: &AnyObject,
            ancestors: &mut Vec<*const AnyObject>,
            result: &mut Option<Vec<AxElement>>,
        ) {
            for child in children {
                let identity = Retained::as_ptr(&child);
                assert!(!ancestors.contains(&identity), "cycle in window accessibility children");
                let object = child.downcast_ref::<ns::NSObject>().expect("window AX child must be an AppKit object");
                // Private window chrome may implement the selector without declaring NSAccessibility.
                let descendants: Option<Retained<ns::NSArray>> =
                    if object.respondsToSelector(sel!(accessibilityChildren)) {
                        // SAFETY: The tested AppKit getter returns a nullable NSArray at +0.
                        unsafe { objc2::msg_send![object, accessibilityChildren] }
                    } else {
                        None
                    };
                if ptr::eq(&*child, form) {
                    assert!(result.is_none(), "window exposes the mounted form more than once");
                    *result = Some(descendants.into_iter().flatten().map(AxElement::observe).collect());
                } else if let Some(descendants) = descendants {
                    // Only guard the current path. A repeated branch must not hide a duplicate form.
                    ancestors.push(identity);
                    visit(&descendants, form, ancestors, result);
                    ancestors.pop();
                }
            }
        }

        let mut result = None;
        if let Some(children) = self.probe_window().accessibilityChildren() {
            visit(&children, &self.form_view(), &mut Vec::new(), &mut result);
        }
        result.expect("window accessibility children do not reach the mounted form")
    }

    pub(crate) fn ax_children(&self) -> Vec<AxElement> {
        Self::children(&self.form_view())
    }

    pub(crate) fn canvas_ax(&self) -> Vec<AxElement> {
        Self::children(self.canvas())
    }

    pub(crate) fn field_ax(&self, id: usize) -> Option<Retained<AnyObject>> {
        // SAFETY: The actual NSTextField is an AppKit accessibility element.
        unsafe { app::NSAccessibilityUnignoredDescendant(&self.text_field(id)) }
    }

    pub(crate) fn ax_focus_element(&self) -> Option<Retained<AnyObject>> {
        self.form_view().accessibilityFocusedUIElement()
    }

    pub(crate) fn ax_hit(&self, x: f32, y: f32) -> Option<Retained<AnyObject>> {
        let point = self.canvas().convertPoint_toView(ns::NSPoint::new(x.into(), y.into()), None);
        let screen = self.probe_window().convertPointToScreen(point);
        self.form_view().accessibilityHitTest(screen)
    }

    fn current_child(&self, identity: &AnyObject) -> Option<Retained<ProtocolObject<dyn NSAccessibility>>> {
        // An observed identity is only a token: send messages only to a child the parent still publishes.
        self.form_view()
            .accessibilityChildren()?
            .into_iter()
            .find(|child| ptr::eq(&**child, identity))
            .map(AxElement::accessible)
    }

    pub(crate) fn ax_frame(&self, identity: &AnyObject) -> form::Frame {
        let child = self.current_child(identity).expect("AX frame target not present");
        let in_window = self.probe_window().convertRectFromScreen(child.accessibilityFrame());
        let local = self.canvas().convertRect_fromView(in_window, None);
        form::Frame {
            x: local.origin.x as f32,
            y: local.origin.y as f32,
            width: local.size.width as f32,
            height: local.size.height as f32,
        }
    }

    pub(crate) fn ax_press(&self, identity: &AnyObject) -> bool {
        self.current_child(identity).is_some_and(|child| {
            child.respondsToSelector(sel!(accessibilityPerformPress)) && child.accessibilityPerformPress()
        })
    }

    pub(crate) fn ax_request_focus(&self, identity: &AnyObject) {
        let child = self.current_child(identity).expect("AX focus target not present");
        assert!(child.respondsToSelector(sel!(setAccessibilityFocused:)), "AX target cannot be focused");
        child.setAccessibilityFocused(true);
    }
}
