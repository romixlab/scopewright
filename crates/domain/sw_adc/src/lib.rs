//! Analog-to-digital converter channels as series tracks.

pub mod channels;
pub mod converter;
mod polling;
pub mod tracks;

pub use converter::Converter;
pub use polling::{PERIOD, PERIOD_MIN, Timer};
