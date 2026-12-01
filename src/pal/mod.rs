// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

/// Private implementation of Linux platform abstractions. Work in progress. Do not remove.
#[cfg(target_os = "linux")]
mod gtk;

/// Private implementation of macOS platform abstractions.
#[cfg(target_os = "macos")]
mod macos;

/// Private implementation of Windows platform abstractions. Work in progress. Do not remove.
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::*;
