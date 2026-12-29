//! The packets of a sound file, whatever tells where they are.

use crate::head::Damage;
use crate::input::Input;
use exact_units::units::Sample;
use exact_units::{Bytes, Count, Index};
use std::io;

/// Most bytes of a packet of a table: far over any real one, the largest being one of Apple Lossless that did not shrink.
pub(crate) const PACKET_MAX: Bytes<u32> = Bytes::new(1 << 20);

/// What a file gives when asked for its next packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// The bytes of a packet, and where its sound belongs.
    Packet(Place),
    /// Something without sound was passed; there may be more.
    Passed,
    /// The file is over.
    End,
}

/// Where the sound of a packet belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    /// Its first sample, counted from the first packet's.
    pub(crate) first: Index<Sample, u64>,
    /// How many it has.
    pub(crate) samples: Count<Sample, u32>,
}

/// What gives the packets of a file one after the other.
pub(crate) trait PacketSource: Send + Sync {
    /// Reads the next packet into `bytes`, or passes what stands in its place.
    ///
    /// # Errors
    ///
    /// Of the source, or that bytes are not here yet: the same call goes on once they are.
    fn next(&mut self, input: &mut Input, damage: &mut Damage, bytes: &mut Vec<u8>) -> io::Result<Next>;

    /// Goes back to the first packet.
    fn rewind(&mut self);

    /// Goes to the packet that holds the sample `to`, counted from the first packet's, or one before it, so the decoder has
    /// what that one builds on: false, and nothing changes, where the file does not say where its packets are.
    fn seek(&mut self, to: Index<Sample, u64>) -> bool {
        let _ = to;
        false
    }

    /// About how many samples a file of `len` holds; none where neither a table nor the first packet says it.
    fn about(&self, len: Bytes<u64>) -> Option<Count<Sample, u64>>;
}
