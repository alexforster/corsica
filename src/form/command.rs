// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::Dispatcher;

/// An operation and the predicate that must hold at the instant it is invoked.
pub struct Command<VM> {
    operation: Operation<VM>,
    enabled: fn(&VM) -> bool,
}

enum Operation<VM> {
    Ordinary(fn(&mut VM)),
    WithDispatcher(fn(&mut VM, Dispatcher<VM>)),
}

// Method pointers are copyable even when the ViewModel is not.
impl<VM> Copy for Operation<VM> {}
impl<VM> Clone for Operation<VM> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<VM> Copy for Command<VM> {}
impl<VM> Clone for Command<VM> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<VM> Command<VM> {
    /// Pair an operation with its live permission check.
    pub fn new(operation: fn(&mut VM), enabled: fn(&VM) -> bool) -> Self {
        Self { operation: Operation::Ordinary(operation), enabled }
    }

    /// Supply this mount's dispatcher to the operation, for work that returns to the UI thread.
    pub fn with_dispatcher(operation: fn(&mut VM, Dispatcher<VM>), enabled: fn(&VM) -> bool) -> Self {
        Self { operation: Operation::WithDispatcher(operation), enabled }
    }

    /// Check permission against the current ViewModel and the exact key being activated.
    /// The predicate borrows the key. Only an allowed operation receives an owned key.
    pub fn targeted<K>(operation: fn(&mut VM, K), enabled: fn(&VM, &K) -> bool) -> TargetedCommand<VM, K> {
        TargetedCommand { operation, enabled }
    }

    pub(super) fn enabled(&self, vm: &VM) -> bool {
        (self.enabled)(vm)
    }

    pub(super) fn invoke(&self, vm: &mut VM, dispatcher: impl FnOnce() -> Dispatcher<VM>) {
        if !self.enabled(vm) {
            return;
        }
        match self.operation {
            Operation::Ordinary(run) => run(vm),
            Operation::WithDispatcher(run) => run(vm, dispatcher()),
        }
    }
}

/// A command that acts on a particular key, independently of the bound selection.
/// Construct one with [`Command::targeted`].
pub struct TargetedCommand<VM, K> {
    operation: fn(&mut VM, K),
    enabled: fn(&VM, &K) -> bool,
}

impl<VM, K> Copy for TargetedCommand<VM, K> {}
impl<VM, K> Clone for TargetedCommand<VM, K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<VM, K: Clone> TargetedCommand<VM, K> {
    pub(super) fn invoke(&self, vm: &mut VM, key: &K) {
        if (self.enabled)(vm, key) {
            (self.operation)(vm, key.clone());
        }
    }
}
