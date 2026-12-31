//! The streams of the fake devices: each sends what a test feeds it, plain or with positions and losses.

pub mod counted;
mod feed;

pub use feed::{FED_MAX, fed, room};
