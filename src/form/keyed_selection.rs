// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared identity and binding rules for controls with one selected key.

use std::any;
use std::fmt;
use std::ptr;
use std::rc;

use super::binding;
use super::mounted;

/// One labeled alternative. Identity is the key, not the label or displayed position.
/// Keys must be distinct within one control; labels may repeat. An ambiguous key,
/// like a missing key, cannot be selected or opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice<K> {
    /// Stable application identity, including when the row moves or changes its label.
    pub key: K,
    /// Text presented to the user.
    pub label: String,
}

impl<K> Choice<K> {
    /// Associate a stable key with its visible label.
    pub fn new(key: K, label: impl Into<String>) -> Self {
        Self { key, label: label.into() }
    }
}

impl<K: Eq> Choice<K> {
    fn index(choices: &[Self], key: &K) -> Option<usize> {
        let mut matches = choices.iter().enumerate().filter(|(_, choice)| &choice.key == key);
        let (index, _) = matches.next()?;
        matches.next().is_none().then_some(index)
    }
}

/// An immutable, key-erased snapshot of ordered choices retained by a platform host.
#[derive(Clone)]
pub struct Rows(rc::Rc<dyn RowData>);

trait RowData: any::Any {
    fn len(&self) -> usize;
    fn label(&self, index: usize) -> &str;
    fn has_target(&self, index: usize) -> bool;
    fn same_rows(&self, other: &Rows) -> bool;
}

impl<K: Eq + 'static> RowData for Vec<Choice<K>> {
    fn len(&self) -> usize {
        Self::len(self)
    }

    fn label(&self, index: usize) -> &str {
        &self[index].label
    }

    fn has_target(&self, index: usize) -> bool {
        self.get(index).is_some_and(|choice| Choice::index(self, &choice.key) == Some(index))
    }

    fn same_rows(&self, other: &Rows) -> bool {
        other.typed::<K>() == Some(self.as_slice())
    }
}

impl Rows {
    pub(super) fn from_choices<K: Eq + 'static>(choices: Vec<Choice<K>>) -> Self {
        Self::from_shared(rc::Rc::new(choices))
    }

    pub(super) fn from_shared<K: Eq + 'static>(choices: rc::Rc<Vec<Choice<K>>>) -> Self {
        Self(choices)
    }

    pub(super) fn matches_choices<K: Eq + 'static>(&self, choices: &[Choice<K>]) -> bool {
        self.typed::<K>() == Some(choices)
    }

    fn typed<K: 'static>(&self) -> Option<&[Choice<K>]> {
        (self.0.as_ref() as &dyn any::Any).downcast_ref::<Vec<Choice<K>>>().map(Vec::as_slice)
    }

    /// Number of displayed choices in this snapshot.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether this snapshot contains no choices.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Visible label for the choice at `index`. Panics if `index >= self.len()`.
    pub fn label(&self, index: usize) -> &str {
        self.0.label(index)
    }

    /// Capture the activated identity before later model writes or native reconciliation.
    /// An invalid or ambiguous row is not a request to clear the selection.
    pub fn target(&self, index: usize) -> Option<RowTarget> {
        self.0.has_target(index).then(|| RowTarget { rows: self.clone(), index })
    }
}

impl fmt::Debug for Rows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries((0..self.len()).map(|index| self.label(index))).finish()
    }
}

impl PartialEq for Rows {
    fn eq(&self, other: &Self) -> bool {
        rc::Rc::ptr_eq(&self.0, &other.0) || self.0.same_rows(other)
    }
}

/// Opaque handle identifying a choice captured from a [`Rows`] snapshot for later validation.
#[derive(Clone, Debug)]
pub struct RowTarget {
    rows: Rows,
    index: usize,
}

impl RowTarget {
    pub(super) fn resolve<K: Eq + 'static>(&self, live: &[Choice<K>]) -> Option<&K> {
        let origin = self.rows.typed::<K>()?;
        let key = &origin[self.index].key;
        // An identical slice was already checked by target(); otherwise check for
        // a key removed or duplicated since the action was captured.
        (ptr::eq(origin, live) || Choice::index(live, key).is_some()).then_some(key)
    }
}

/// One erased declaration per control; hosts see the selection without knowing its key type.
pub trait BoundSelection<VM> {
    fn enabled(&self, vm: &VM) -> bool;
    fn snapshot(&self, vm: &VM) -> mounted::Value;
    fn refresh(&self, vm: &VM, rows: &mut Rows, selected: &mut Option<usize>, enabled: &mut bool) -> bool;
    fn select(&self, vm: &mut VM, target: Option<RowTarget>);
}

pub struct Selection<VM, K: Clone + 'static> {
    name: String,
    binding: binding::Binding<VM, Option<K>>,
    enabled: fn(&VM) -> bool,
}

impl<VM, K: Clone + Eq + 'static> Selection<VM, K> {
    pub fn new(name: String, binding: binding::Binding<VM, Option<K>>) -> Self {
        Self { name, binding, enabled: |_| true }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_enabled_when(&mut self, enabled: fn(&VM) -> bool) {
        self.enabled = enabled;
    }

    pub fn enabled(&self, vm: &VM) -> bool {
        (self.enabled)(vm)
    }

    pub fn selected(&self, vm: &VM, choices: &[Choice<K>]) -> Option<usize> {
        self.selected_with_hint(vm, choices, None)
    }

    pub fn refresh(
        &self,
        vm: &VM,
        choices: &[Choice<K>],
        choices_unchanged: bool,
        selected: &mut Option<usize>,
        enabled: &mut bool,
    ) -> bool {
        let hint = choices_unchanged.then_some(*selected).flatten();
        let next_selected = self.selected_with_hint(vm, choices, hint);
        let next_enabled = self.enabled(vm);
        let changed = *selected != next_selected || *enabled != next_enabled;
        *selected = next_selected;
        *enabled = next_enabled;
        changed
    }

    fn selected_with_hint(&self, vm: &VM, choices: &[Choice<K>], previous: Option<usize>) -> Option<usize> {
        self.binding.with_value(vm, |key| {
            key.as_ref().and_then(|key| {
                previous
                    .filter(|&index| choices.get(index).is_some_and(|choice| &choice.key == key))
                    .or_else(|| Choice::index(choices, key))
            })
        })
    }

    pub fn select(&self, vm: &mut VM, target: Option<RowTarget>, resolve: impl FnOnce(&VM, &RowTarget) -> Option<K>) {
        if !self.enabled(vm) {
            return;
        }
        let requested = match target {
            Some(target) => {
                let Some(key) = resolve(vm, &target) else { return };
                Some(key)
            }
            None => None,
        };
        self.binding.write(vm, requested);
    }
}
