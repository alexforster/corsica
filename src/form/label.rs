// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::element;
use super::mounted;

/// Noninteractive text computed from the current ViewModel.
pub struct Label<VM> {
    sizing: element::Sizing,
    control: LabelControl<VM>,
}

impl<VM> Label<VM> {
    size_setters!();

    /// Supply a text formatter re-evaluated on each snapshot and refresh.
    pub fn new(text: fn(&VM) -> String) -> Self {
        Self { sizing: element::Sizing::default(), control: LabelControl { text } }
    }
}

impl<VM> From<Label<VM>> for element::Element<VM> {
    fn from(label: Label<VM>) -> Self {
        Self::control(label.sizing, element::Control::Label(label.control))
    }
}

pub struct LabelControl<VM> {
    text: fn(&VM) -> String,
}

impl<VM> LabelControl<VM> {
    pub fn snapshot(&self, vm: &VM) -> mounted::Value {
        mounted::Value::Label { text: (self.text)(vm) }
    }

    pub fn refresh(&self, vm: &VM, text: &mut String) -> bool {
        let next_text = (self.text)(vm);
        if *text == next_text {
            return false;
        }
        *text = next_text;
        true
    }
}
