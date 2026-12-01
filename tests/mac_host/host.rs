// Exercise the shipping application handler, without making Mount or its state a public API.
#[path = "../../src/pal/macos/host/delivery.rs"]
mod delivery;

#[path = "."]
mod window {
    include!("../../src/pal/macos/host/window.rs");

    #[path = "host_test.rs"]
    pub(crate) mod checks;
}

pub(crate) use window::checks;
