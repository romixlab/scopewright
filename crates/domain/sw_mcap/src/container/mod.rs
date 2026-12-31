//! The container: its records, a writer of chunks with an index, and a reader that is fed the bytes.
//!
//! Every number is little endian. A file is the [MAGIC], records of the data section up to the `Data End`, those of the
//! summary, a `Footer` and the magic again.

mod compress;
mod error;
mod put;
mod read;
mod take;
mod write;

pub use error::McapError;
pub use read::{Batch, Channel, Message, Reader, Schema};
pub use write::{ChannelText, SchemaText, Writer};

use ww_si::Bytes;

/// What a file begins and ends with.
pub const MAGIC: [u8; 8] = [0x89, b'M', b'C', b'A', b'P', 0x30, b'\r', b'\n'];

/// Most bytes of a record that is read, a compressed chunk above all. Writers make chunks of some MiB at most.
pub const RECORD_BYTES_MAX: Bytes<u64> = Bytes::new(64 << 20);
/// Most bytes a chunk may have once it is decompressed.
pub const CHUNK_BYTES_MAX: Bytes<u64> = Bytes::new(128 << 20);
/// Most bytes of all schemas of a file.
pub const SCHEMAS_BYTES_MAX: usize = 64 << 20;
/// Most schemas, and most channels, of a file.
pub const CHANNELS_MAX: usize = 4_096;
/// Most faults that are told one by one.
pub const FAULTS_MAX: usize = 32;

/// The kinds of records, named as the specification names them.
pub(crate) mod op {
    pub(crate) const HEADER: u8 = 0x01;
    pub(crate) const FOOTER: u8 = 0x02;
    pub(crate) const SCHEMA: u8 = 0x03;
    pub(crate) const CHANNEL: u8 = 0x04;
    pub(crate) const MESSAGE: u8 = 0x05;
    pub(crate) const CHUNK: u8 = 0x06;
    // spirit-level: allow(exact-units-plain-number) a kind of record, no position
    pub(crate) const MESSAGE_INDEX: u8 = 0x07;
    // spirit-level: allow(exact-units-plain-number) a kind of record, no position
    pub(crate) const CHUNK_INDEX: u8 = 0x08;
    pub(crate) const ATTACHMENT: u8 = 0x09;
    pub(crate) const STATISTICS: u8 = 0x0b;
    pub(crate) const METADATA: u8 = 0x0c;
    // spirit-level: allow(exact-units-plain-number) a kind of record, no position
    pub(crate) const METADATA_INDEX: u8 = 0x0d;
    pub(crate) const SUMMARY_OFFSET: u8 = 0x0e;
    pub(crate) const DATA_END: u8 = 0x0f;
}

/// The bytes before a record's content: its kind and its length.
pub(crate) const HEAD_LENGTH: Bytes<u64> = Bytes::new(9);
/// The bytes of a message before its data.
pub(crate) const MESSAGE_HEAD_BYTES: usize = 22;
