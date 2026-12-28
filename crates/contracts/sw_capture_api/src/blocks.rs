//! Tracks of generated data, filled in blocks (SCR-13): the levels of digital lines, single-precision numbers and the
//! frames of a CAN bus, each kept as a recording of it is, so that lanes, sounds, filters and heat maps read them.

#[cfg(feature = "std")]
use crate::SampledOwned;
use crate::{MADE_TRACKS_MAX, NAME_MAX, Sampled};
use sw_api_types::{SessionTime, TAPE_NAME_MAX};
use ww_api::prelude::*;
use ww_si::Fixed;
use ww_si::prefix::One;
use ww_si::units::Baud;

/// Most samples one call appends to a track of levels: the longest run of bytes a script holds.
pub const BLOCK_LEVELS_MAX: usize = 100_000;
/// Most frames one call appends to a track of CAN frames.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const BLOCK_FRAMES_MAX: usize = 1024;
/// Most lines of a track of levels: a sample is a byte, a bit for each line.
pub const BLOCK_LINES_MAX: u16 = 8;
/// Most data bytes of a classic CAN frame.
pub const FRAME_DATA_MAX: usize = 8;
/// Highest identifier of a standard CAN frame, which has 11 bits.
pub const FRAME_ID_MAX: u16 = 0x7FF;

/// The bit rate of a CAN bus.
pub type BusRate = Fixed<Baud, One, u32>;

/// What a track of generated data holds.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum BlockKind<'i> {
    /// Levels of 1 to [BLOCK_LINES_MAX] digital lines, a channel each: `append_levels` fills it.
    Levels(Sampled<'i>),
    /// Plain numbers in single precision, as a sound file keeps them: `append_samples` fills it.
    Numbers(Sampled<'i>),
    /// Frames of a CAN bus at this bit rate: `append_frames` fills it. The name of the track is that of the bus.
    CanFrames(BusRate),
}

/// A track of generated data to make.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewBlockTrack<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// What it holds. The pace of its samples is a whole number of samples a second: `500 kHz`.
    pub holds: BlockKind<'i>,
}

/// Tracks of generated data to make at once, on a run of their own.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewBlockTracks<'i> {
    /// The tape they go on, by name; `None` takes the gathering tape.
    pub tape: Option<MaxLen<&'i str, TAPE_NAME_MAX>>,
    /// The tracks, at least one.
    pub tracks: MaxLen<RefVec<'i, NewBlockTrack<'i>>, MADE_TRACKS_MAX>,
}

/// A classic CAN data frame to append.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BusFrame<'i> {
    /// When it starts, at or after the start of the frame before.
    pub at: SessionTime,
    /// Its standard identifier, 0 to [FRAME_ID_MAX].
    pub id: u16,
    /// Its data.
    pub data: MaxLen<RefVec<'i, u8>, FRAME_DATA_MAX>,
}
