// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::mem;

use super::native;
use super::target;
use crate::Dispatcher;
use crate::form;

/// The value the displayed control offered at press time, not a toggle of future VM state.
pub enum Activation {
    Button(usize),
    Check(usize, bool),
    Radio(target::Target, form::RowTarget),
}

impl Activation {
    pub fn target(&self) -> target::Target {
        match self {
            Self::Button(id) | Self::Check(id, _) => target::Target::leaf(*id),
            Self::Radio(target, _) => *target,
        }
    }
}

enum Gesture {
    Space(Activation),
    Pointer { activation: Activation, inside: bool },
}

/// Synchronous callback target. Nothing in this type reads or writes an AppKit object.
pub struct Interaction<VM: 'static> {
    form: form::Form<VM>,
    dirty: bool,
    gesture: Option<Gesture>,
    dispatcher: Dispatcher<VM>,
}

impl<VM: 'static> Interaction<VM> {
    pub fn new(form: form::Form<VM>, dispatcher: Dispatcher<VM>) -> Self {
        Self { form, dirty: true, gesture: None, dispatcher }
    }

    pub fn form(&self) -> &form::Form<VM> {
        &self.form
    }

    pub fn form_mut(&mut self) -> &mut form::Form<VM> {
        &mut self.form
    }

    /// Whether a presentation refresh has been requested since the last flush.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Request a presentation refresh on the next flush.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Report and clear whether a presentation refresh was requested.
    pub fn take_dirty(&mut self) -> bool {
        mem::take(&mut self.dirty)
    }

    /// Whether `target`'s owning leaf is currently enabled for user interaction.
    pub fn allows(&self, target: target::Target) -> bool {
        self.form.enabled(target.id)
    }

    /// Route a semantic native or accessibility input into the gesture machine and form.
    pub fn handle_input(&mut self, input: native::Input) {
        match input {
            native::Input::Edit(id, committed) => self.form.edit(id, committed),
            native::Input::Select(id, row) => self.form.select(id, row),
            native::Input::Open(id, row) => self.form.open(id, row),
            native::Input::Activate(action) => self.activate(action),
            native::Input::Refresh => (),
            native::Input::CancelGesture => self.gesture = None,
            native::Input::Space { action, down: true, repeat: false } if self.allows(action.target()) => {
                self.gesture = Some(Gesture::Space(action))
            }
            native::Input::Space { action, down: false, .. } => {
                if let Some(Gesture::Space(pressed)) = self.gesture.take()
                    && pressed.target() == action.target()
                {
                    self.activate(pressed);
                }
            }
            native::Input::Space { .. } => (),
            native::Input::Pointer { phase, hit } => match phase {
                native::PointerPhase::Down => {
                    self.gesture = hit
                        .filter(|hit| self.allows(hit.target()))
                        .map(|activation| Gesture::Pointer { activation, inside: true })
                }
                native::PointerPhase::Move => {
                    if let Some(Gesture::Pointer { activation, inside }) = &mut self.gesture {
                        *inside = Some(activation.target()) == hit.as_ref().map(Activation::target);
                    }
                }
                native::PointerPhase::Up => {
                    if let Some(Gesture::Pointer { activation, .. }) = self.gesture.take()
                        && Some(activation.target()) == hit.as_ref().map(Activation::target)
                    {
                        self.activate(activation);
                    }
                }
            },
        }
        self.mark_changed();
    }

    fn activate(&mut self, action: Activation) {
        match action {
            Activation::Button(id) => self.form.invoke(id, || self.dispatcher.clone()),
            Activation::Check(id, proposed) => self.form.check(id, proposed),
            Activation::Radio(target, key) => self.form.select(target.id, Some(key)),
        }
    }

    /// Currently depressed control face, or `None` when no gesture is active or the pointer
    /// has dragged outside the pressed target.
    pub fn pressed(&self) -> Option<target::Target> {
        match self.gesture.as_ref()? {
            Gesture::Space(action) | Gesture::Pointer { activation: action, inside: true } => Some(action.target()),
            Gesture::Pointer { inside: false, .. } => None,
        }
    }

    /// Cancel any in-flight gesture and mark the form dirty, e.g. when the window loses focus.
    pub fn deactivate(&mut self) {
        self.gesture = None;
        self.dirty = true;
    }

    /// Apply a posted ViewModel mutation and reconcile any active gesture against the new state.
    pub fn update_model(&mut self, update: impl FnOnce(&mut VM)) {
        self.form.update(update);
        self.mark_changed();
    }

    fn mark_changed(&mut self) {
        if let Some(Gesture::Space(action) | Gesture::Pointer { activation: action, .. }) = &self.gesture
            && !self.allows(action.target())
        {
            self.gesture = None;
        }
        self.dirty = true;
    }
}
