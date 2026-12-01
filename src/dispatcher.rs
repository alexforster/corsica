// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::sync;

pub type Update<VM> = Box<dyn FnOnce(&mut VM) + Send>;

/// Posts to one mount's UI thread. Clones never keep the mount or its ViewModel alive.
/// Successive posts from one producer run in order, never inline. Closing drops undelivered work.
pub struct Dispatcher<VM> {
    send: sync::Arc<dyn Fn(Update<VM>) + Send + Sync>,
}

impl<VM> Clone for Dispatcher<VM> {
    fn clone(&self) -> Self {
        Self { send: self.send.clone() }
    }
}

impl<VM> Dispatcher<VM> {
    #[cfg(target_os = "macos")]
    pub(crate) fn new(send: impl Fn(Update<VM>) + Send + Sync + 'static) -> Self {
        Self { send: sync::Arc::new(send) }
    }

    /// Queue a write, wake the event loop, and return without borrowing application state.
    pub fn post(&self, update: impl FnOnce(&mut VM) + Send + 'static) {
        (self.send)(Box::new(update));
    }
}
