//! The devices under the roles and what is recorded of them: the `hub` area, the sources and inputs the devices serve,
//! `capture.record` with its streams and sound cards, and what goes on by itself once a device is back (REC-19). [firmware] updates the devices, each out of the session meanwhile (DEV-4).
//!
//! The app is reached through [RecordHost] and its sessions through [RecordedSession]; `sw_commands` implements both,
//! and [firmware::FirmwareHost].

mod arrivals;
pub mod can_frames;
pub mod can_timers;
pub mod cuts;
pub mod delay_tracks;
pub mod firmware;
mod host;
pub mod hub;
pub mod keeper;
pub mod lines;
mod marks;
mod observing;
#[cfg(not(target_arch = "wasm32"))]
pub mod outside;
#[cfg(not(target_arch = "wasm32"))]
mod placed;
pub mod readings;
pub mod record;
mod registers;
#[cfg(not(target_arch = "wasm32"))]
pub mod sound_take;
pub mod sources;
mod state;
mod stop;
pub mod stray;
mod streaming;
pub mod take_layout;
#[cfg(not(target_arch = "wasm32"))]
mod takes;
mod timers;
pub mod waiting;

pub use host::{RecordHost, RecordedSession};
