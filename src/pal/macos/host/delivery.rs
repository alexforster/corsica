// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pairs UI-thread inputs with event-loop wakes and rejects events from other mounts.

use std::cell;
use std::collections;
use std::mem;
use std::rc;
use std::sync;
use std::sync::atomic;

use winit::event_loop;

use super::super::accessibility;
use super::super::native;
use crate::Dispatcher;
use crate::dispatcher;

/// The Send envelope posted to the event loop. It never contains native input.
pub struct Event<VM> {
    live: sync::Arc<atomic::AtomicBool>,
    queued: Queued<VM>,
}

#[cfg(test)]
impl<VM> Event<VM> {
    pub fn is_model_write(&self) -> bool {
        matches!(self.queued, Queued::Write(_))
    }
}

enum Queued<VM> {
    Write(dispatcher::Update<VM>),
    Accessible(accessibility::Action),
    Deferred(DeferredAddress),
    Wake,
}

/// An event accepted for the current mount, with any deferred input resolved.
pub enum Delivery<VM> {
    Write(dispatcher::Update<VM>),
    Accessible(accessibility::Action),
    NativeInput(native::Input),
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct DeferredAddress(u64);

#[derive(Default)]
struct Mailbox {
    next: u64,
    pending: collections::HashMap<DeferredAddress, native::Input>,
}

impl Mailbox {
    fn post(&mut self, input: native::Input, wake: impl FnOnce(DeferredAddress) -> bool) -> bool {
        let address = DeferredAddress(self.next);
        self.next = self.next.checked_add(1).expect("a single mount cannot enqueue u64::MAX deferred inputs");
        self.pending.insert(address, input);
        if wake(address) {
            return true;
        }
        self.pending.remove(&address);
        false
    }
}

/// A worker-visible address, with no reference to the mount or UI-thread state.
struct Route<VM: 'static> {
    live: sync::Arc<atomic::AtomicBool>,
    proxy: sync::Arc<event_loop::EventLoopProxy<Event<VM>>>,
}

impl<VM: 'static> Clone for Route<VM> {
    fn clone(&self) -> Self {
        Self { live: self.live.clone(), proxy: self.proxy.clone() }
    }
}

impl<VM: 'static> Route<VM> {
    fn is_open(&self) -> bool {
        self.live.load(atomic::Ordering::Acquire)
    }

    fn send(&self, queued: Queued<VM>) -> bool {
        self.is_open() && self.proxy.send_event(Event { live: self.live.clone(), queued }).is_ok()
    }
}

/// Owns the receiver and the UI-thread mailbox for one mount.
pub struct MountDelivery<VM: 'static> {
    route: Route<VM>,
    mailbox: rc::Rc<cell::RefCell<Mailbox>>,
}

impl<VM: 'static> MountDelivery<VM> {
    pub fn new(proxy: sync::Arc<event_loop::EventLoopProxy<Event<VM>>>) -> Self {
        let route = Route { live: sync::Arc::new(atomic::AtomicBool::new(true)), proxy };
        Self { route, mailbox: rc::Rc::default() }
    }

    pub fn dispatcher(&self) -> Dispatcher<VM> {
        let route = self.route.clone();
        Dispatcher::new(move |update| {
            route.send(Queued::Write(update));
        })
    }

    /// Defer native input on the UI thread. `true` means the event loop accepted its wake,
    /// not that the action ran. Each wake delivers only its own input, in queue order.
    pub fn deferred_input_handler(&self) -> impl Fn(native::Input) -> bool + 'static {
        let mailbox = self.mailbox.clone();
        let route = self.route.clone();
        move |input| mailbox.borrow_mut().post(input, |address| route.send(Queued::Deferred(address)))
    }

    /// Wake the event loop to flush native state already invalidated on the UI thread.
    pub fn wake_handler(&self) -> impl Fn() + 'static {
        let route = self.route.clone();
        move || {
            route.send(Queued::Wake);
        }
    }

    pub fn accessibility_handler(&self) -> impl Fn(accessibility::Action) + Send + Sync + 'static {
        let route = self.route.clone();
        move |action| {
            route.send(Queued::Accessible(action));
        }
    }

    /// Validate and resolve an event-loop envelope for this mount.
    /// Returns `None` if the event belongs to another or closed mount, if a deferred input was
    /// already discarded, or if the event was a pure wake with no payload to dispatch.
    pub fn receive(&self, event: Event<VM>) -> Option<Delivery<VM>> {
        // Check identity before touching the mailbox: a replacement mount can reuse addresses.
        if !sync::Arc::ptr_eq(&event.live, &self.route.live) || !self.route.is_open() {
            return None;
        }
        match event.queued {
            Queued::Write(update) => Some(Delivery::Write(update)),
            Queued::Accessible(action) => Some(Delivery::Accessible(action)),
            Queued::Deferred(address) => self.mailbox.borrow_mut().pending.remove(&address).map(Delivery::NativeInput),
            Queued::Wake => None,
        }
    }

    /// Stop accepting sends and deliveries. Discard any pending native inputs.
    pub fn close(&self) {
        self.route.live.store(false, atomic::Ordering::Release);
        // Dropping an input can also drop application-owned row keys.
        let pending = mem::take(&mut self.mailbox.borrow_mut().pending);
        drop(pending);
    }
}
