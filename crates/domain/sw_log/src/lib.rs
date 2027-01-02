//! Device logs as a text track, defmt frames decoded with the firmware's table.
//!
//! - [log] is what a device sent, as it came.
//! - [firmware] is the file a firmware was built as; it reads the frames.
//! - `search` finds that file on this PC by the build id of the device, and `released` among the vendor's releases.
//! - [lines] is the log as lines to show. A frame nobody can read is a line too: its bytes, and why.

pub mod build_id;
pub mod firmware;
#[cfg(any(test, feature = "test-support"))]
pub mod fixture;
pub mod lines;
pub mod log;
pub mod opened;
#[cfg(not(target_arch = "wasm32"))]
pub mod released;
#[cfg(not(target_arch = "wasm32"))]
pub mod search;

mod decode;
mod layout;
mod off_thread;
mod rzcobs;
mod show;
mod table;

pub use off_thread::off_thread;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_describe as _;
