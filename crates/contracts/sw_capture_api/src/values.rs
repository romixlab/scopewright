//! What many tracks say at one time: the value in effect on each, how old it may get, or why there is none (TL-382).

use crate::{ITEM_LINE_MAX, ItemPlace, NAME_MAX, TrackKind};
use sw_api_types::{ItemRef, SessionTime, TrackRef};
use ww_api::prelude::*;

/// Most tracks one page of values tells of.
pub const VALUES_PAGE_MAX: usize = 100;
/// Most tracks one read of values names.
pub const VALUES_TRACKS_MAX: usize = 1_024;

/// Which tracks to read the values of, and when.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ValuesQuery<'i> {
    /// The tracks, answered in this order; one named twice is answered once. Empty: every track `tracks` lists, in its
    /// order.
    pub tracks: MaxLen<RefVec<'i, TrackRef>, VALUES_TRACKS_MAX>,
    /// The time.
    pub at: SessionTime,
    /// The page starts after this track.
    pub after: Option<TrackRef>,
    /// The most tracks to answer, at most [VALUES_PAGE_MAX].
    pub limit: u16,
}

/// One page of values.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ValuesPage<'i> {
    /// What each track says, at most [VALUES_PAGE_MAX].
    pub values: MaxLen<RefVec<'i, TrackValue<'i>>, VALUES_PAGE_MAX>,
    /// The tracks named that the session does not have, or whose run does not read.
    pub gone: MaxLen<RefVec<'i, TrackRef>, VALUES_PAGE_MAX>,
    /// The cursor of the next page; `None` after the last.
    pub next: Option<TrackRef>,
}

/// What one track says at a time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TrackValue<'i> {
    /// The track.
    pub track: TrackRef,
    /// Its name, as `tracks` lists it.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// How its items lie in time.
    pub kind: TrackKind,
    /// The value in effect, or why there is none.
    pub value: ValueAt<'i>,
}

/// The value of a track at a time, as its lane shows it at the playhead.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum ValueAt<'i> {
    /// The last item at or before the time.
    Held(HeldValue<'i>),
    /// Its first item comes later.
    BeforeFirst {
        /// When that starts.
        first: SessionTime,
    },
    /// Nothing was recorded then: items were lost, the link was down, or a series paused.
    Gap {
        /// Since when.
        from: SessionTime,
        /// When the next item came; `None` while none did.
        to: Option<SessionTime>,
    },
    /// Its recording ended before.
    Ended {
        /// When.
        at: SessionTime,
    },
    /// It holds no item.
    Empty,
    /// It could not be read.
    Unreadable,
}

/// A value in effect.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct HeldValue<'i> {
    /// The item.
    pub item: ItemPlace,
    /// The item as a selection or a link keeps it; `None` until what was recorded around it is final.
    pub lasting: Option<ItemRef>,
    /// Since when it holds: the start of the item.
    pub since: SessionTime,
    /// When the item ended, for a span; it may lie before the time asked for.
    pub end: Option<SessionTime>,
    /// Its one-line text, with its unit, and with its uncertainty where that is known: `1.204 ± 0.003 V`.
    pub line: MaxLen<&'i str, ITEM_LINE_MAX>,
    /// Its number, for an item that is one number.
    pub number: Option<ValueNumber<'i>>,
    /// When the next item is due at the pace of the track: a value still held then is late. The pace of a series whose
    /// samples come at times of their own is the longest of its last steps. `None` for a track without a pace: events, states, a
    /// number a device tells when it changes.
    pub due: Option<SessionTime>,
}

/// A number with its unit.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ValueNumber<'i> {
    /// The number, in `unit`.
    pub number: f64,
    /// The unit: `V`, or `mA` on a track made in it; empty for a plain number.
    pub unit: MaxLen<&'i str, NAME_MAX>,
    /// How far off the number may be (TL-387); `None` where nobody says so. The value is never said to be exact then.
    #[default = None]
    pub uncertainty: Option<Uncertainty>,
}

/// How far off a number may be, both ways, and who says so.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct Uncertainty {
    /// The number may be this much less or more, in its unit.
    pub plus_minus: f64,
    /// Where that comes from.
    pub source: UncertaintySource,
}

/// Where the uncertainty of a number comes from.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum UncertaintySource {
    /// The accuracy the device declares for the item in its API: the two parts, added.
    Declared {
        /// The part that grows with the reading: 0.001 for 0.1 %.
        of_reading: f64,
        /// The part every reading has, in the unit of the number.
        fixed: f64,
    },
    /// The number is a mean that the app computed: one standard deviation of the samples it averaged.
    Averaged,
}
