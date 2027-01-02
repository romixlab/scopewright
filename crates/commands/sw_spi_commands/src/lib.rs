//! SPI buses over the command API: a bus watched as a job (SPI-2).
//!
//! Every call comes through the gate of the app that serves it first. No command here configures a bus.

mod bus;
mod failure;
mod frame;
mod place;
mod track;
mod watch;

pub use watch::watch;
