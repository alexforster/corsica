// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::ptr;

use objc2::MainThreadOnly;
use objc2_app_kit as app;

use super::super::target;
use super::tree;
use crate::form;

impl tree::NativeState {
    /// Report logical focus only for the responder the window actually accepted.
    pub fn focused_target(&self) -> Option<target::Target> {
        let responder = self.parent.window()?.firstResponder()?;
        let is_responder = |candidate: &app::NSResponder| ptr::eq(&*responder, candidate);
        if is_responder(&self.canvas) {
            return self.drawn_focus.get();
        }
        self.leaves()
            .iter()
            .position(|leaf| match leaf {
                tree::Leaf::Field(field) => field.owns_responder(&responder),
                tree::Leaf::List(list) => list.owns_responder(&responder),
                _ => false,
            })
            .map(target::Target::leaf)
    }

    pub fn focused(&self) -> Option<usize> {
        self.focused_target().map(|target| target.id)
    }

    /// Focus leaf `id` (entering a radio group at its selected or first option).
    /// Returns whether the window accepted the focus change.
    pub fn focus(&self, id: usize) -> bool {
        let option = match self.leaves().get(id) {
            Some(tree::Leaf::Drawn(tree::Face::Radio(radio))) => radio.initial_option(),
            _ => None,
        };
        self.focus_target(target::Target { id, option })
    }

    /// Focus `target` if its control is enabled and attached to a window. Cancels active canvas
    /// tracking on drawn-focus changes and sends `Input::Refresh` when the accepted responder changes.
    /// Returns whether the window accepted `target` as focused.
    pub fn focus_target(&self, target: target::Target) -> bool {
        let Some(leaf) = self.leaves().get(target.id) else { return false };
        let Some(window) = self.parent.window() else { return false };
        let before = self.focused_target();
        match leaf {
            tree::Leaf::Field(field) if target.option.is_none() => {
                if before == Some(target) {
                    return true;
                }
                window.makeFirstResponder(Some(field.view()));
            }
            tree::Leaf::List(list) if target.option.is_none() => {
                if !list.focus(&window) {
                    return false;
                }
            }
            tree::Leaf::Drawn(_) if self.activation(target).is_some() => {
                if before == Some(target) {
                    return true;
                }
                self.canvas.cancel_tracking();
                let previous = self.drawn_focus.replace(Some(target));
                if !window.makeFirstResponder(Some(&self.canvas)) || self.focused_target() != Some(target) {
                    self.drawn_focus.set(previous);
                }
            }
            _ => return false,
        }
        let accepted = self.focused_target();
        if before != accepted {
            self.send(tree::Input::Refresh);
        }
        accepted == Some(target)
    }

    /// Advance focus in `direction`, respecting macOS Full Keyboard Access for drawn controls.
    /// Returns whether a focusable leaf accepted focus.
    pub fn traverse(&self, direction: tree::FocusDirection) -> bool {
        let leaves = self.leaves();
        if leaves.is_empty() {
            return false;
        }
        let backwards = direction == tree::FocusDirection::Backward;
        let full_keyboard_access =
            app::NSApplication::sharedApplication(self.parent.mtm()).isFullKeyboardAccessEnabled();
        let mut cursor = self.focused().unwrap_or(if backwards { 0 } else { leaves.len() - 1 });
        for _ in leaves {
            cursor =
                if backwards { cursor.checked_sub(1).unwrap_or(leaves.len() - 1) } else { (cursor + 1) % leaves.len() };
            if (full_keyboard_access || matches!(leaves[cursor], tree::Leaf::Field(_) | tree::Leaf::List(_)))
                && self.focus(cursor)
            {
                return true;
            }
        }
        false
    }

    /// Move focus and selection to the adjacent option in the currently focused radio group.
    /// Returns whether the event was consumed by a focused radio group.
    pub fn step_radio(&self, direction: tree::FocusDirection) -> bool {
        let Some(target::Target { id, option: Some(active) }) = self.focused_target() else { return false };
        let tree::Leaf::Drawn(tree::Face::Radio(radio)) = &self.leaves()[id] else { return false };
        let Some(next) = radio.adjacent_option(active, direction == tree::FocusDirection::Backward) else {
            return true;
        };
        let target = target::Target::radio(id, next);
        if let Some(action) = self.activation(target)
            && self.focus_target(target)
        {
            self.send(tree::Input::Activate(action));
        }
        true
    }

    /// If focus currently rests on a disabled control (or was lost when one became disabled),
    /// move focus to another enabled control, falling back to `fallback` when none are available.
    pub fn repair_focus(&self, before: Option<usize>, values: &[form::Value], fallback: &app::NSResponder) {
        if let Some(id) = self.focused().or(before)
            && values.get(id).is_some_and(|value| !value.is_enabled())
        {
            self.move_from_disabled(id, fallback);
        }
    }

    fn move_from_disabled(&self, disabled: usize, fallback: &app::NSResponder) {
        // Prefer an enabled text field before falling back to any other focusable control.
        for (id, leaf) in self.leaves().iter().enumerate() {
            if id != disabled && matches!(leaf, tree::Leaf::Field(_)) && self.focus(id) {
                return;
            }
        }
        for id in 0..self.leaves().len() {
            if id != disabled && self.focus(id) {
                return;
            }
        }
        self.drawn_focus.set(None);
        if let Some(window) = self.parent.window() {
            window.makeFirstResponder(Some(fallback));
        }
        self.send(tree::Input::Refresh);
    }
}
