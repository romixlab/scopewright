//! SPI buses over the command API: a bus watched as a job (SPI-2).
//!
//! Every call comes through the gate of the app that serves it first. No command here configures a bus.

mod watch;

pub use watch::watch;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_spi as _;
