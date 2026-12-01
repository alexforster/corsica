// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::mem;

use super::command;
use super::element;
use super::mounted;
use crate::Dispatcher;

/// A named control that invokes a command.
pub struct Button<VM> {
    sizing: element::Sizing,
    control: ButtonControl<VM>,
}

impl<VM> Button<VM> {
    size_setters!();

    /// Declare a button that uses the command for every activation source.
    pub fn new(name: impl Into<String>, command: command::Command<VM>) -> Self {
        Self { sizing: element::Sizing::default(), control: ButtonControl { name: name.into(), command } }
    }
}

impl<VM> From<Button<VM>> for element::Element<VM> {
    fn from(button: Button<VM>) -> Self {
        Self::control(button.sizing, element::Control::Button(button.control))
    }
}

pub struct ButtonControl<VM> {
    name: String,
    command: command::Command<VM>,
}

impl<VM> ButtonControl<VM> {
    pub fn enabled(&self, vm: &VM) -> bool {
        self.command.enabled(vm)
    }

    pub fn invoke(&self, vm: &mut VM, dispatcher: impl FnOnce() -> Dispatcher<VM>) {
        self.command.invoke(vm, dispatcher);
    }

    pub fn snapshot(&self, vm: &VM) -> mounted::Value {
        mounted::Value::Button { name: self.name.clone(), enabled: self.enabled(vm) }
    }

    pub fn refresh(&self, vm: &VM, enabled: &mut bool) -> bool {
        let next_enabled = self.enabled(vm);
        mem::replace(enabled, next_enabled) != next_enabled
    }
}
