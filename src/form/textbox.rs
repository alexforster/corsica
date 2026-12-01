// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::binding;
use super::element;
use super::mounted;

/// An editable text control with an accessible name.
pub struct Textbox<VM> {
    sizing: element::Sizing,
    control: TextboxControl<VM>,
}

impl<VM> Textbox<VM> {
    size_setters!();

    /// Name the field for accessibility and bind its committed text.
    pub fn new(name: impl Into<String>, binding: binding::Binding<VM>) -> Self {
        Self { sizing: element::Sizing::default(), control: TextboxControl { name: name.into(), binding } }
    }
}

impl<VM> From<Textbox<VM>> for element::Element<VM> {
    fn from(textbox: Textbox<VM>) -> Self {
        Self::control(textbox.sizing, element::Control::Textbox(textbox.control))
    }
}

pub struct TextboxControl<VM> {
    name: String,
    binding: binding::Binding<VM>,
}

impl<VM> TextboxControl<VM> {
    pub fn edit(&self, vm: &mut VM, text: String) {
        self.binding.write(vm, text);
    }

    pub fn snapshot(&self, vm: &VM) -> mounted::Value {
        mounted::Value::Textbox { name: self.name.clone(), text: self.binding.read(vm).into() }
    }

    pub fn refresh(&self, vm: &VM, text: &mut String) -> bool {
        let next_text = self.binding.read(vm);
        if text == next_text {
            return false;
        }
        next_text.clone_into(text);
        true
    }
}
