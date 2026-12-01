// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The macOS window host.
//!
//! Input starts in the AppKit responders under `native`. `interaction` tracks
//! gestures and routes semantic actions to the portable `form` and its ViewModel.
//! `native/focus.rs` owns the window's responder lookup, traversal, and fallback.
//!
//! `host::Mount::flush` reads back the model, reconciles native views, and lays out
//! the form before publishing accessibility and drawing. For an on-canvas control,
//! start in `controls`; for the AppKit-backed textbox or list, start in
//! `native/editor.rs` or `native/list.rs`.

mod accessibility;
mod appearance;
mod controls;
mod drawing;
mod host;
mod interaction;
mod native;
mod native_chrome;
mod target;

pub use host::Window;
pub use host::WindowError;
