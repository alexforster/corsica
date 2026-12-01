// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::element;
use super::keyed_selection;
use super::layout;
use crate::Dispatcher;
use crate::Spacing;

/// Owned presentation snapshot of one mounted control leaf.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Textbox { name: String, text: String },
    Checkbox { name: String, checked: bool, enabled: bool },
    RadioGroup { name: String, rows: keyed_selection::Rows, selected: Option<usize>, enabled: bool },
    List { name: String, rows: keyed_selection::Rows, selected: Option<usize>, enabled: bool, has_open: bool },
    Button { name: String, enabled: bool },
    Label { text: String },
}

impl Value {
    /// Whether this control is currently enabled for user interaction.
    /// Textboxes are always enabled; noninteractive labels return `true`.
    pub fn is_enabled(&self) -> bool {
        match self {
            Self::Checkbox { enabled, .. }
            | Self::RadioGroup { enabled, .. }
            | Self::List { enabled, .. }
            | Self::Button { enabled, .. } => *enabled,
            Self::Textbox { .. } | Self::Label { .. } => true,
        }
    }
}

/// Mounted form owning a ViewModel, its flattened controls in declaration order, and layout state.
pub struct Form<VM> {
    vm: VM,
    controls: Vec<element::Control<VM>>,
    layout: layout::Layout,
}

impl<VM> Form<VM> {
    /// Mount a declared view tree together with its ViewModel.
    pub fn new(element: element::Element<VM>, vm: VM) -> Self {
        let (layout, controls) = layout::Layout::mount(element);
        Self { vm, controls, layout }
    }

    /// Borrow the owned ViewModel for read-only projections (such as deriving a window theme).
    pub fn read<R>(&self, project: impl FnOnce(&VM) -> R) -> R {
        project(&self.vm)
    }

    /// Apply a text edit to leaf `id` (0-based declaration index). Ignores invalid or non-textbox IDs.
    pub fn edit(&mut self, id: usize, text: String) {
        if let Some(element::Control::Textbox(textbox)) = self.controls.get(id) {
            textbox.edit(&mut self.vm, text);
        }
    }

    /// Apply a checked state to leaf `id` (0-based declaration index). Ignores invalid or non-checkbox IDs.
    pub fn check(&mut self, id: usize, checked: bool) {
        if let Some(element::Control::Checkbox(checkbox)) = self.controls.get(id) {
            checkbox.check(&mut self.vm, checked);
        }
    }

    /// Apply a selection to leaf `id` (0-based declaration index). Ignores invalid or non-selection IDs.
    pub fn select(&mut self, id: usize, target: Option<keyed_selection::RowTarget>) {
        match self.controls.get(id) {
            Some(element::Control::List(control)) => control.select(&mut self.vm, target),
            Some(element::Control::RadioGroup(control)) => control.select(&mut self.vm, target),
            _ => (),
        }
    }

    /// Trigger the list's open command for leaf `id` (0-based declaration index). Ignores non-list IDs.
    pub fn open(&mut self, id: usize, target: keyed_selection::RowTarget) {
        if let Some(element::Control::List(control)) = self.controls.get(id) {
            control.open(&mut self.vm, target);
        }
    }

    /// Invoke the button's command for leaf `id` (0-based declaration index).
    /// `dispatcher` is evaluated lazily only when the button's command is enabled.
    pub fn invoke(&mut self, id: usize, dispatcher: impl FnOnce() -> Dispatcher<VM>) {
        if let Some(element::Control::Button(button)) = self.controls.get(id) {
            button.invoke(&mut self.vm, dispatcher);
        }
    }

    /// Whether leaf `id` (0-based declaration index) is an enabled button, checkbox, list, or radio group.
    pub fn enabled(&self, id: usize) -> bool {
        match self.controls.get(id) {
            Some(element::Control::Button(button)) => button.enabled(&self.vm),
            Some(element::Control::Checkbox(checkbox)) => checkbox.enabled(&self.vm),
            Some(element::Control::List(control)) => control.enabled(&self.vm),
            Some(element::Control::RadioGroup(control)) => control.enabled(&self.vm),
            _ => false,
        }
    }

    /// Mutate the owned ViewModel directly.
    pub fn update(&mut self, write: impl FnOnce(&mut VM)) {
        write(&mut self.vm);
    }

    /// Read one owned value per leaf, in declaration order.
    pub fn snapshot(&self) -> Vec<Value> {
        self.controls
            .iter()
            .map(|control| match control {
                element::Control::Textbox(textbox) => textbox.snapshot(&self.vm),
                element::Control::Checkbox(checkbox) => checkbox.snapshot(&self.vm),
                element::Control::List(control) => control.snapshot(&self.vm),
                element::Control::RadioGroup(control) => control.snapshot(&self.vm),
                element::Control::Button(button) => button.snapshot(&self.vm),
                element::Control::Label(label) => label.snapshot(&self.vm),
            })
            .collect()
    }

    /// Update a snapshot from this mount in declaration order. Each flag reports whether the
    /// corresponding value changed. Both slices must match this mount's control count and kinds.
    pub fn refresh(&self, values: &mut [Value], changed: &mut [bool]) {
        assert_eq!(values.len(), self.controls.len(), "one value is required per control");
        assert_eq!(changed.len(), self.controls.len(), "one change flag is required per control");
        for (index, ((control, value), changed)) in self.controls.iter().zip(values).zip(changed).enumerate() {
            let mismatch = || -> ! { panic!("value at index {index} does not match the mounted control kind") };
            *changed = match control {
                element::Control::Textbox(textbox) => {
                    let Value::Textbox { text, .. } = value else { mismatch() };
                    textbox.refresh(&self.vm, text)
                }
                element::Control::Checkbox(checkbox) => {
                    let Value::Checkbox { checked, enabled, .. } = value else { mismatch() };
                    checkbox.refresh(&self.vm, checked, enabled)
                }
                element::Control::List(control) => {
                    let Value::List { rows, selected, enabled, .. } = value else { mismatch() };
                    control.refresh(&self.vm, rows, selected, enabled)
                }
                element::Control::RadioGroup(control) => {
                    let Value::RadioGroup { rows, selected, enabled, .. } = value else { mismatch() };
                    control.refresh(&self.vm, rows, selected, enabled)
                }
                element::Control::Button(button) => {
                    let Value::Button { enabled, .. } = value else { mismatch() };
                    button.refresh(&self.vm, enabled)
                }
                element::Control::Label(label) => {
                    let Value::Label { text } = value else { mismatch() };
                    label.refresh(&self.vm, text)
                }
            };
        }
    }

    /// Return the minimum window content size as `[width, height]` in logical points.
    /// Supply one measurement per leaf in declaration order.
    pub fn minimum_size(&mut self, measurements: &[layout::LeafMeasurement], spacing: &Spacing) -> [f32; 2] {
        self.layout.minimum(measurements, spacing)
    }

    /// Return one frame per leaf in declaration order. `available` is `[width, height]`
    /// in logical points. Supply measurements in the same order.
    pub fn layout(
        &mut self,
        available: [f32; 2],
        measurements: &[layout::LeafMeasurement],
        spacing: &Spacing,
    ) -> Vec<layout::Frame> {
        self.layout.frames(available, measurements, spacing)
    }
}
