//! The wait for the next item that passes a filter (SCR-1).

use crate::{Detail, ItemFilter, ItemView};
#[cfg(feature = "std")]
use crate::{ItemFilterOwned, ItemViewOwned};
use sw_api_types::{SessionTime, TrackRef};
use ww_api::prelude::*;
use ww_si::Millis;

/// Most tracks one wait looks at.
pub const WAIT_TRACKS_MAX: usize = 16;
/// Longest wait of one call; a longer one is called again with [Waited::TimedOut]'s time.
pub const WAIT_MAX: Millis<u32> = Millis::new(60_000);
/// Most waits at once in the app; one more is refused.
pub const WAITS_MAX: usize = 64;

/// Which item to wait for.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct WaitSpec<'i> {
    /// The tracks it may come on, at least one.
    pub tracks: MaxLen<RefVec<'i, TrackRef>, WAIT_TRACKS_MAX>,
    /// Which items count.
    pub filter: ItemFilter<'i>,
    /// Only items that start at or after this time; `None` takes the time of the call, so items recorded before do not
    /// count.
    pub after: Option<SessionTime>,
    /// How long to wait, at most [WAIT_MAX].
    pub at_most: Millis<u32>,
    /// How much of the item to answer.
    pub detail: Detail,
}

/// How a wait ended.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum Waited<'i> {
    /// This item came, the first of all tracks that passes the filter.
    Item(ItemView<'i>),
    /// None came in time.
    TimedOut {
        /// Every item that starts before this time was looked at: the next wait goes on from here. While a track is
        /// recorded it is no later than the last item of the track, and earlier where an item may still come before
        /// that one. An item that comes later still, or a state set back in time, is found by a wait from an earlier
        /// time.
        until: SessionTime,
    },
    /// The tracks stopped recording and hold no such item: none can come.
    Ended,
}
