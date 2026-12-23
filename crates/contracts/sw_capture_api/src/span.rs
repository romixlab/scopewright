//! A span of time saved as a clip of its own (SCR-1).

use sw_api_types::{TAPE_NAME_MAX, TimeRange, TrackRef};
use ww_api::prelude::*;

/// Most tracks one saved span names.
pub const SPAN_TRACKS_MAX: usize = 64;

/// A span of time to save as a tape of its own: the tracks' items that lie in it, at the times they have.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SpanSpec<'i> {
    /// The time it covers.
    pub range: TimeRange,
    /// The tracks it takes; empty takes each track of the session with an item in the range.
    pub tracks: MaxLen<RefVec<'i, TrackRef>, SPAN_TRACKS_MAX>,
    /// The name of the tape it becomes.
    pub name: MaxLen<&'i str, TAPE_NAME_MAX>,
}
