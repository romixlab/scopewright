//! MCAP files (FILE-27, FILE-28): messages with a time and a schema, as Foxglove, Rerun and the tools of ROS 2 open them.
//!
//! - [container] writes and reads the container, from the specification at <https://mcap.dev/spec>.
//! - [McapFormat] is the export: rows, samples, CAN frames and levels as protobuf messages whose descriptor is in the file.
//! - [add] puts the reader into a module of file readers. It reads messages in protobuf, JSON and the CDR of ROS 2.
//!
//! A file is untrusted: every length is checked before its use and every count has a limit named `_MAX`. A damaged or cut
//! file is read as far as it goes, and whatever is not read is told with the reason.

pub mod container;
mod decode;
mod export;
mod import;
mod wire;

pub use export::McapFormat;
pub use import::{FrameItems, FrameItemsOwned, MCAP, add};

/// The extensions of the files, in lower case.
pub const MCAP_EXTENSIONS: &[&str] = &["mcap"];

/// Reads one message of any bytes by any schema, and says how many values it has: for the fuzz target alone, as the reader
/// itself needs a host.
#[must_use]
pub fn values_of(schema: &container::Schema, encoding: &str, data: &[u8]) -> Option<ww_si::Count<ww_si::units::Item, u64>> {
    decode::values_of(schema, encoding, data)
}
