// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::binding;
use super::element;
use super::mounted;

/// A named, two-state checkbox. Its setter receives the requested Boolean, not a toggle.
pub struct Checkbox<VM> {
    sizing: element::Sizing,
    control: CheckboxControl<VM>,
}

impl<VM> Checkbox<VM> {
    size_setters!();

    /// Bind the checkmark to a Boolean. A setter may reject a request or update other model state.
    pub fn new(name: impl Into<String>, binding: binding::Binding<VM, bool>) -> Self {
        Self {
            sizing: element::Sizing::default(),
            control: CheckboxControl { name: name.into(), binding, enabled: |_| true },
        }
    }

    /// Gate user requests, checking the predicate again at delivery. Defaults to enabled.
    pub fn enabled_when(mut self, enabled: fn(&VM) -> bool) -> Self {
        self.control.enabled = enabled;
        self
    }
}

impl<VM> From<Checkbox<VM>> for element::Element<VM> {
    fn from(checkbox: Checkbox<VM>) -> Self {
        Self::control(checkbox.sizing, element::Control::Checkbox(checkbox.control))
    }
}

pub struct CheckboxControl<VM> {
    name: String,
    binding: binding::Binding<VM, bool>,
    enabled: fn(&VM) -> bool,
}

impl<VM> CheckboxControl<VM> {
    pub fn enabled(&self, vm: &VM) -> bool {
        (self.enabled)(vm)
    }

    pub fn check(&self, vm: &mut VM, checked: bool) {
        if self.enabled(vm) {
            self.binding.write(vm, checked);
        }
    }

    pub fn snapshot(&self, vm: &VM) -> mounted::Value {
        mounted::Value::Checkbox { name: self.name.clone(), checked: self.binding.read(vm), enabled: self.enabled(vm) }
    }

    pub fn refresh(&self, vm: &VM, checked: &mut bool, enabled: &mut bool) -> bool {
        let next_checked = self.binding.read(vm);
        let next_enabled = self.enabled(vm);
        let changed = *checked != next_checked || *enabled != next_enabled;
        *checked = next_checked;
        *enabled = next_enabled;
        changed
    }
}
