//! What can be wrong with the data an analyzer gives.

use core::fmt;
use ww_si::units::{Bit, Channel, Sample};
use ww_si::{Bytes, Count, Fixed, Index, prefix::One};

/// Why a chunk of a capture is not taken. The capture ends there, as what follows would stand at a wrong time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkFault {
    /// A word of this many bits is none a capture of so many channels has: 1, 2, 4, 8, 16 or 32, and a bit for each.
    Width {
        /// The bits of a word.
        width: Fixed<Bit, One, u8>,
        /// The channels captured.
        channels: usize,
    },
    /// The chunk begins at another sample than the one asked for.
    Begins {
        /// The one asked for.
        asked: Index<Sample, u32>,
        /// The first of the chunk.
        got: Index<Sample, u32>,
    },
    /// The chunk brings nothing, so the readout would never end.
    Empty,
    /// The chunk goes on past the samples asked for.
    Past {
        /// The sample it goes to.
        to: Index<Sample, u32>,
    },
    /// The chunk has fewer bytes than its samples take.
    Short {
        /// The bytes its samples take.
        needed: Bytes<u64>,
        /// The bytes it has.
        got: Bytes<u64>,
    },
    /// The transitions are of another channel than the one asked for.
    Channel {
        /// The one asked for, by its place in the capture.
        asked: Index<Channel, u8>,
        /// The one that came.
        got: Index<Channel, u8>,
    },
    /// An edge does not come after the one before it, or lies outside the chunk.
    Edge {
        /// Where it is said to be.
        at: Index<Sample, u32>,
    },
    /// The capture ended with more samples than the device said it would take.
    More {
        /// The samples it says it holds.
        samples: Count<Sample, u32>,
    },
}

impl fmt::Display for ChunkFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Width { width, channels } => write!(f, "the device gives words of {} bits for {channels} channels", width.get()),
            Self::Begins { asked, got } => write!(f, "the device gave sample {} where {} was asked for", got.get(), asked.get()),
            Self::Empty => f.write_str("the device gave a chunk without a sample"),
            Self::Past { to } => write!(f, "the device gave samples up to {}, past those asked for", to.get()),
            Self::Short { needed, got } => write!(f, "the device gave {} bytes for samples of {}", got.get(), needed.get()),
            Self::Channel { asked, got } => write!(f, "the device gave channel {} where {} was asked for", got.get(), asked.get()),
            Self::Edge { at } => write!(f, "the device gave an edge at sample {}, out of its order", at.get()),
            Self::More { samples } => write!(f, "the device holds {} samples, more than it said it would take", samples.get()),
        }
    }
}

impl core::error::Error for ChunkFault {}
