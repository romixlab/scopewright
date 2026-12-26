//! Updates the firmware of a Portwright over USB with Portwright's own update code (DEV-4).
//!
//! [PortwrightUpdater] is `sw_dfu`'s `FirmwareUpdater` over `portwright-core`. That code decides which image a dongle
//! takes: an unsigned, changed or older one and one for another board are refused there, and nothing here allows them.
//!
//! The crate is empty on the web: a browser page has no USB bootloader to write to.
// the update nests the client's and the bootloader's futures deeper than the default 128
#![recursion_limit = "256"]

#[cfg(not(target_arch = "wasm32"))]
mod error;
#[cfg(not(target_arch = "wasm32"))]
mod updater;
#[cfg(not(target_arch = "wasm32"))]
mod worker;

#[cfg(not(target_arch = "wasm32"))]
pub use error::{ThreadError, UpdateError};
#[cfg(not(target_arch = "wasm32"))]
pub use updater::{PortwrightUpdater, Site};
