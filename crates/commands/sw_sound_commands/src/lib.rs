//! Sound files, and files of items such as captures of packets, taken into a session: found by path, read as a job, dated,
//! and taken out again.
//!
//! The commands of `session.tapes` on sound files (FILE-2, FILE-4) work over a [SoundHost], the app that serves them. Every
//! call comes through the gate of that app first; which file a caller that is no person may read is decided here, as the
//! file is found ([sound::named_file]).

#[cfg(not(target_arch = "wasm32"))]
pub mod file;
mod host;
#[cfg(not(target_arch = "wasm32"))]
mod items_file;
mod marks;
#[cfg(not(target_arch = "wasm32"))]
mod older_lanes;
#[cfg(not(target_arch = "wasm32"))]
pub mod onto;
mod reading;
pub mod sound;

#[cfg(not(target_arch = "wasm32"))]
pub use host::Undecoded;
pub use host::{Room, SoundHost, SoundSession};
#[cfg(not(target_arch = "wasm32"))]
pub use items_file::take_in as take_items_in;
pub use reading::{Readers, TASK as READ_TASK};
