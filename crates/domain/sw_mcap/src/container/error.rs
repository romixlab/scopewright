//! What is wrong with a file.

use core::fmt;
use ww_si::Bytes;

/// Why a file, or a part of it, does not read. What was read before it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum McapError {
    /// The file begins as no MCAP file does.
    NotMcap,
    /// The file ends without its end mark: what wrote it was stopped, or its copy was.
    Cut {
        /// Where the last record begins that is not whole.
        at: Bytes<u64>,
    },
    /// A record or a chunk is longer than is read; it is passed over.
    TooLong {
        /// Where the record begins.
        at: Bytes<u64>,
    },
    /// A record contradicts itself.
    Damaged {
        /// Where the record begins, or the chunk it is in.
        at: Bytes<u64>,
        /// What is wrong with it.
        why: &'static str,
    },
    /// A chunk does not decompress to its end.
    Compressed {
        /// Where the chunk begins.
        at: Bytes<u64>,
        /// What the decompressor said.
        why: String,
    },
    /// A chunk is compressed in a way that is not known; it is passed over.
    UnknownCompression {
        /// Where the chunk begins.
        at: Bytes<u64>,
        /// The name the chunk gives.
        name: String,
    },
    /// The file has more schemas or channels than are read.
    TooMany,
}

impl fmt::Display for McapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotMcap => f.write_str("the file does not begin as an MCAP file does"),
            Self::Cut { at } => write!(f, "the file ends without its end mark, in or after the record at byte {}", at.get()),
            Self::TooLong { at } => write!(f, "the record at byte {} is too long and is passed over", at.get()),
            Self::Damaged { at, why } => write!(f, "the record at byte {} is damaged: {why}", at.get()),
            Self::Compressed { at, why } => write!(f, "the chunk at byte {} does not decompress to its end: {why}", at.get()),
            Self::UnknownCompression { at, name } => {
                write!(f, "the chunk at byte {} is compressed by {name:?}, which is not known", at.get())
            }
            Self::TooMany => write!(f, "the file has more than {} schemas or channels", super::CHANNELS_MAX),
        }
    }
}

impl core::error::Error for McapError {}
