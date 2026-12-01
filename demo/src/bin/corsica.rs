// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Corsica interactive demo: document library and live theme toggling.

#[cfg(target_os = "macos")]
use std::error;
#[cfg(not(target_os = "macos"))]
use std::process;

#[cfg(not(target_os = "macos"))]
use corsica::View;
use corsica_demo::Workspace;
use corsica_demo::WorkspaceView;

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn error::Error>> {
    corsica::Window::new(WorkspaceView, Workspace::new()).theme_from(Workspace::theme).run()?;
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() -> process::ExitCode {
    let _ = (WorkspaceView.build(), Workspace::new());
    eprintln!("The Corsica demo window requires macOS.");
    process::ExitCode::FAILURE
}
