// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::rc;

use super::binding;
use super::element;
use super::keyed_selection;
use super::mounted;

/// A fixed group with one bound selection for all its radio buttons.
/// A missing or ambiguous bound key displays no selection without editing the ViewModel.
pub struct RadioGroup<VM, K: Clone + Eq + 'static> {
    sizing: element::Sizing,
    selection: keyed_selection::Selection<VM, K>,
    choices: Vec<keyed_selection::Choice<K>>,
}

impl<VM, K: Clone + Eq + 'static> RadioGroup<VM, K> {
    size_setters!();

    /// Declare the choices in reading order. Their keys must be distinct within this group.
    pub fn new(
        name: impl Into<String>,
        choices: impl IntoIterator<Item = keyed_selection::Choice<K>>,
        binding: binding::Binding<VM, Option<K>>,
    ) -> Self {
        Self {
            sizing: element::Sizing::default(),
            selection: keyed_selection::Selection::new(name.into(), binding),
            choices: choices.into_iter().collect(),
        }
    }

    /// Gate selection requests, checking the predicate again at delivery. Defaults to enabled.
    pub fn enabled_when(mut self, enabled: fn(&VM) -> bool) -> Self {
        self.selection.set_enabled_when(enabled);
        self
    }
}

impl<VM: 'static, K: Clone + Eq + 'static> From<RadioGroup<VM, K>> for element::Element<VM> {
    fn from(group: RadioGroup<VM, K>) -> Self {
        let RadioGroup { sizing, selection, choices } = group;
        let choices = rc::Rc::new(choices);
        Self::control(sizing, element::Control::RadioGroup(Box::new(RadioControl { selection, choices })))
    }
}

struct RadioControl<VM, K: Clone + 'static> {
    selection: keyed_selection::Selection<VM, K>,
    choices: rc::Rc<Vec<keyed_selection::Choice<K>>>,
}

impl<VM, K: Clone + Eq + 'static> keyed_selection::BoundSelection<VM> for RadioControl<VM, K> {
    fn enabled(&self, vm: &VM) -> bool {
        self.selection.enabled(vm)
    }

    fn snapshot(&self, vm: &VM) -> mounted::Value {
        let selected = self.selection.selected(vm, &self.choices);
        let enabled = self.enabled(vm);
        let name = self.selection.name().to_owned();
        let rows = keyed_selection::Rows::from_shared(self.choices.clone());
        mounted::Value::RadioGroup { name, rows, selected, enabled }
    }

    fn refresh(
        &self,
        vm: &VM,
        _: &mut keyed_selection::Rows,
        selected: &mut Option<usize>,
        enabled: &mut bool,
    ) -> bool {
        self.selection.refresh(vm, &self.choices, true, selected, enabled)
    }

    fn select(&self, vm: &mut VM, target: Option<keyed_selection::RowTarget>) {
        self.selection.select(vm, target, |_, target| target.resolve(&self.choices).cloned());
    }
}
