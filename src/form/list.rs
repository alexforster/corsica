// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::borrow;

use super::binding;
use super::command;
use super::element;
use super::keyed_selection;
use super::mounted;

/// A single-selection list whose rows come from the current ViewModel.
/// An absent or ambiguous bound key displays no selection without changing the binding.
/// Selecting a row never invokes Open; Open never writes the selection.
pub struct List<VM, K: Clone + Eq + 'static> {
    sizing: element::Sizing,
    selection: keyed_selection::Selection<VM, K>,
    items: ListSource<VM, K>,
    open: Option<command::TargetedCommand<VM, K>>,
}

impl<VM, K: Clone + Eq + 'static> List<VM, K> {
    size_setters!();

    /// Bind a live, ordered slice and a selection. Keys must be distinct within that slice;
    /// retain each item's key across reorders and label changes. An unchanged slice is
    /// not copied on refresh.
    pub fn new(
        name: impl Into<String>,
        items: fn(&VM) -> &[keyed_selection::Choice<K>],
        binding: binding::Binding<VM, Option<K>>,
    ) -> Self {
        Self::with_source(name.into(), ListSource::Borrowed(items), binding)
    }

    /// Derive ordered rows from the current ViewModel without storing them in it.
    /// The projection runs when the list is read, including when validating a captured
    /// selection or Open request. Return distinct keys that stay stable across reorders
    /// and label changes.
    pub fn derived(
        name: impl Into<String>,
        items: fn(&VM) -> Vec<keyed_selection::Choice<K>>,
        binding: binding::Binding<VM, Option<K>>,
    ) -> Self {
        Self::with_source(name.into(), ListSource::Derived(items), binding)
    }

    fn with_source(name: String, items: ListSource<VM, K>, binding: binding::Binding<VM, Option<K>>) -> Self {
        Self {
            sizing: element::Sizing::default(),
            selection: keyed_selection::Selection::new(name, binding),
            items,
            open: None,
        }
    }

    /// Handle activation of a particular row. Delivery checks this list's enablement, that
    /// the key still identifies one item, and the command's predicate for that key. A failed
    /// check drops the request; the current selection is neither substituted nor changed.
    pub fn on_open(mut self, command: command::TargetedCommand<VM, K>) -> Self {
        self.open = Some(command);
        self
    }

    /// Gate both selection and Open, checking the predicate again at delivery. Defaults to enabled.
    pub fn enabled_when(mut self, enabled: fn(&VM) -> bool) -> Self {
        self.selection.set_enabled_when(enabled);
        self
    }
}

impl<VM: 'static, K: Clone + Eq + 'static> From<List<VM, K>> for element::Element<VM> {
    fn from(list: List<VM, K>) -> Self {
        let List { sizing, selection, items, open } = list;
        Self::control(sizing, element::Control::List(Box::new(ListControl { selection, items, open })))
    }
}

enum ListSource<VM, K> {
    Borrowed(fn(&VM) -> &[keyed_selection::Choice<K>]),
    Derived(fn(&VM) -> Vec<keyed_selection::Choice<K>>),
}

impl<VM, K: Clone + 'static> ListSource<VM, K> {
    fn read<'a>(&self, vm: &'a VM) -> borrow::Cow<'a, [keyed_selection::Choice<K>]> {
        match self {
            Self::Borrowed(read) => borrow::Cow::Borrowed(read(vm)),
            Self::Derived(read) => borrow::Cow::Owned(read(vm)),
        }
    }
}

struct ListControl<VM, K: Clone + 'static> {
    selection: keyed_selection::Selection<VM, K>,
    items: ListSource<VM, K>,
    open: Option<command::TargetedCommand<VM, K>>,
}

pub trait MountedList<VM>: keyed_selection::BoundSelection<VM> {
    fn open(&self, vm: &mut VM, target: keyed_selection::RowTarget);
}

impl<VM, K: Clone + Eq + 'static> keyed_selection::BoundSelection<VM> for ListControl<VM, K> {
    fn enabled(&self, vm: &VM) -> bool {
        self.selection.enabled(vm)
    }

    fn snapshot(&self, vm: &VM) -> mounted::Value {
        let live = self.items.read(vm);
        let selected = self.selection.selected(vm, &live);
        let enabled = self.enabled(vm);
        let name = self.selection.name().to_owned();
        let rows = keyed_selection::Rows::from_choices(live.into_owned());
        mounted::Value::List { name, rows, selected, enabled, has_open: self.open.is_some() }
    }

    fn refresh(
        &self,
        vm: &VM,
        rows: &mut keyed_selection::Rows,
        selected: &mut Option<usize>,
        enabled: &mut bool,
    ) -> bool {
        let live = self.items.read(vm);
        let rows_changed = !rows.matches_choices(&live);
        let selection_changed = self.selection.refresh(vm, &live, !rows_changed, selected, enabled);
        if rows_changed {
            *rows = keyed_selection::Rows::from_choices(live.into_owned());
        }
        rows_changed || selection_changed
    }

    fn select(&self, vm: &mut VM, target: Option<keyed_selection::RowTarget>) {
        self.selection.select(vm, target, |vm, target| target.resolve(&self.items.read(vm)).cloned());
    }
}

impl<VM, K: Clone + Eq + 'static> MountedList<VM> for ListControl<VM, K> {
    fn open(&self, vm: &mut VM, target: keyed_selection::RowTarget) {
        let Some(command) = self.open else { return };
        if !self.selection.enabled(vm) {
            return;
        }
        let Some(key) = target.resolve(&self.items.read(vm)) else { return };
        command.invoke(vm, key);
    }
}

#[cfg(test)]
#[path = "list_test.rs"]
mod tests;
