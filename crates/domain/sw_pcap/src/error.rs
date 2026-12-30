//! Why a capture does not read, or not to its end.

use core::fmt;
use ww_si::Bytes;

/// Why a capture does not read, or not to its end. The packets read before it stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PcapError {
    /// The file begins as no capture does.
    NotACapture,
    /// The file ends within a packet: what wrote it was stopped, or its copy was.
    Cut {
        /// Where the packet or block begins that is not whole.
        at: Bytes<u64>,
    },
    /// A packet or block says it is longer than [BLOCK_MAX](crate::BLOCK_MAX): the file is damaged there.
    TooLong {
        /// Where it begins.
        at: Bytes<u64>,
    },
    /// A block contradicts itself or the blocks before it: the file is damaged there.
    Damaged {
        /// Where the block begins.
        at: Bytes<u64>,
        /// What is wrong with it.
        why: &'static str,
    },
    /// The file has more interfaces than [INTERFACES_MAX](crate::INTERFACES_MAX).
    TooManyInterfaces,
}

impl fmt::Display for PcapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotACapture => f.write_str("the file is no pcap or pcapng capture"),
            Self::Cut { at } => write!(f, "the file ends within the packet at byte {}", at.get()),
            Self::TooLong { at } => write!(f, "the packet at byte {} is too long to be one", at.get()),
            Self::Damaged { at, why } => write!(f, "the block at byte {} is damaged: {why}", at.get()),
            Self::TooManyInterfaces => write!(f, "the file has more than {} interfaces", crate::INTERFACES_MAX),
        }
    }
}

impl core::error::Error for PcapError {}
