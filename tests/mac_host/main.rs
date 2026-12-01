//! White-box Mac acceptance tests run AppKit on the process main thread. Use the same
//! private module tree as the library, without publishing a harness API to consumers.
#![allow(dead_code, unused_imports)]

#[cfg(target_os = "macos")]
#[path = "../../src"]
mod implementation {
    pub(crate) mod contrast;
    pub(crate) mod dispatcher;
    pub(crate) mod form;
    pub(crate) mod pal {
        pub(crate) mod macos {
            mod accessibility {
                include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pal/macos/accessibility.rs"));

                impl Accessibility {
                    pub(super) fn activated(&self) -> bool {
                        self.snapshot.borrow().activated
                    }
                }
            }
            mod appearance;
            mod controls;
            mod drawing;
            mod interaction;
            mod native;
            mod native_chrome;
            mod target;
            // Only the white-box executable compiles scenarios in the host's private scope.
            #[path = "../../../tests/mac_host/host.rs"]
            mod host;
            pub(crate) use host::checks::run_checks;
        }
    }
    pub(crate) mod theme;
}
#[cfg(target_os = "macos")]
pub use dispatcher::Dispatcher;
#[cfg(target_os = "macos")]
use form::*;
#[cfg(target_os = "macos")]
use implementation::*;
#[cfg(target_os = "macos")]
use theme::*;

fn main() {
    #[cfg(target_os = "macos")]
    pal::macos::run_checks();
}
