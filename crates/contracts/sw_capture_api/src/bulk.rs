//! Many samples at once, as a stream of blocks (SCR-1): a reply of `items` ends at [READ_REPLY_MAX](crate::READ_REPLY_MAX).

use crate::NAME_MAX;
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most samples in one block: with a time for each it takes 32 KiB.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const BLOCK_SAMPLES_MAX: usize = 2048;

/// Which samples to read.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SamplesSpec {
    /// The track: a series or a state of numbers.
    pub track: TrackRef,
    /// Which of its channels, 0 the first.
    pub channel: u16,
    /// The time to read.
    pub range: TimeRange,
}

/// The times of a block's samples.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum BlockTimes<'i> {
    /// The samples lie evenly: the first at `start`, each `step` after the one before.
    Even {
        /// When the first lies.
        start: SessionTime,
        /// The time between two.
        step: Nanos<u64>,
    },
    /// Each sample has a time of its own, as many as there are values.
    Each(MaxLen<RefVec<'i, SessionTime>, BLOCK_SAMPLES_MAX>),
}

/// Samples that follow each other in time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct SampleBlock<'i> {
    /// When its samples lie.
    pub times: BlockTimes<'i>,
    /// Their values, in [Self::unit].
    pub values: MaxLen<RefVec<'i, f64>, BLOCK_SAMPLES_MAX>,
    /// The values' unit: `V`; empty for a plain number.
    pub unit: MaxLen<&'i str, NAME_MAX>,
    /// Samples lost between the block before and this one.
    pub lost: Count<Item, u64>,
}
