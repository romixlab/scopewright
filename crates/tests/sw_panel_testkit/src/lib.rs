//! Portwright's mock in a session and a panel opened on it by its kind, for the tests of the device panels.
//!
//! It is a crate of its own, so that the app's tests do not reach the mock's firmware crates.

mod bench;

pub use bench::{Bench, FRAMES_MAX, Opened, ROLE, shows, texts, until};
pub use sw_ui_testkit::snapshot_options;
