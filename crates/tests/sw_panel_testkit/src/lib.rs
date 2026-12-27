//! Portwright's mock in a session and a panel opened on it by its kind, for the tests of the device panels.
//!
//! It is a crate of its own, so that the app's tests do not reach the mock's firmware crates.

mod bench;
mod clock;

pub use bench::{Bench, Opened, ROLE, shows, texts, until, until_some};
pub use clock::HeldClock;
pub use sw_ui_testkit::snapshot_options;
