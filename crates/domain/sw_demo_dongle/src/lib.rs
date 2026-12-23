//! The pretend dongle of the demo (PLAT-10): Portwright's own mock in this process, mounted as a device.
//!
//! - [Mount]: the mock with a connection to it, and what the mock does not serve put in its place. The tests' mock
//!   dongle is the same mount.
//! - [DemoPortwright]: makes the dongle of the demo, with a phone that charges over USB PD, a button and a pin that
//!   change now and then, and a log.
//!
//! The mock needs a thread, so the crate is empty on the web.

#[cfg(not(target_arch = "wasm32"))]
mod dongle;
#[cfg(not(target_arch = "wasm32"))]
mod fed;
#[cfg(not(target_arch = "wasm32"))]
mod mount;
#[cfg(not(target_arch = "wasm32"))]
mod script;

#[cfg(not(target_arch = "wasm32"))]
pub use dongle::{DemoPortwright, PRODUCT};
#[cfg(not(target_arch = "wasm32"))]
pub use fed::{Backlog, FED_MAX};
#[cfg(not(target_arch = "wasm32"))]
pub use mount::{Mount, MountError};
#[cfg(not(target_arch = "wasm32"))]
pub use portwright_mock as mock;
