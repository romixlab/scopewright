//! Device logs as a text track, defmt frames decoded with the firmware's table.
//!
//! - [log] is what a device sent, as it came.
//! - [firmware] is the file a firmware was built as; it reads the frames.
//! - [lines] is the log as lines to show. A frame nobody can read is a line too: its bytes, and why.

pub mod firmware;
#[cfg(any(test, feature = "test-support"))]
pub mod fixture;
pub mod lines;
pub mod log;

mod decode;
mod layout;
mod rzcobs;
mod show;
mod table;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_describe as _;
