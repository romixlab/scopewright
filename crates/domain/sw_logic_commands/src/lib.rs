//! The logic analyzer over the command API: a capture as a job, from arming the device to its lane (LA-1).
//!
//! The commands of `session.logic` work over a [LogicHost], the app that serves them. Every call comes through the gate of
//! that app first.

mod analyzer;
mod capture;
mod failure;
mod host;
mod in_use;
mod places;
mod readout;
mod stream;

pub use analyzer::capabilities;
pub use capture::{TASK, capture};
pub use host::{LogicHost, LogicSession};
pub use in_use::InUse;
pub use places::sources_with;
pub use stream::stream;
