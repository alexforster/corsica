// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

mod textbox;
pub(super) use textbox::TextboxImpl;

/// Private implementation of Linux platform abstractions.
#[cfg(target_os = "linux")]
mod gtk;
#[cfg(target_os = "linux")]
pub(super) use gtk::{
    Textbox,
};

/// Private implementation of macOS platform abstractions.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(super) use macos::{
    Textbox,
};

/// Private implementation of Windows platform abstractions.
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(super) use windows::{
    Textbox,
};
