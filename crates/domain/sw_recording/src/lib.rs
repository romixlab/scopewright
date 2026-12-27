//! The devices under the roles and what is recorded of them: the `hub` area, the sources and inputs the devices serve,
//! `capture.record` with its streams and sound cards, and what goes on by itself once a device is back (REC-19).
//!
//! The app is reached through [RecordHost] and its sessions through [RecordedSession]; `sw_commands` implements both.

mod host;
pub mod hub;
pub mod keeper;
pub mod lines;
mod marks;
mod observing;
pub mod readings;
pub mod record;
mod registers;
#[cfg(not(target_arch = "wasm32"))]
pub mod sound_take;
pub mod sources;
pub mod stray;
pub mod take_layout;
pub mod waiting;

pub use host::{RecordHost, RecordedSession};
