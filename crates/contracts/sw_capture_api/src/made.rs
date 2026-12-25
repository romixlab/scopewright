//! Tracks a script or an agent makes: created with a kind and a unit, then filled in order (SCR-1).

use crate::{NAME_MAX, TrackKind, VALUE_TEXT_MAX};
use sw_api_types::{SessionTime, TAPE_NAME_MAX, TrackRef};
use ww_api::prelude::*;
#[cfg(feature = "std")]
use ww_si::AnyQuantityOwned;
use ww_si::units::Item;
use ww_si::{AnyQuantity, Count, Nanos};

/// Most tracks one call makes; they share one run and one clock.
pub const MADE_TRACKS_MAX: usize = 16;
/// Most values one call appends to a track.
pub const MADE_VALUES_MAX: usize = 1024;
/// Most numbers one call appends to a series, those of all its channels together.
pub const MADE_NUMBERS_MAX: usize = 16_384;
/// Most channels of a series a caller makes.
pub const MADE_CHANNELS_MAX: u16 = 16;
/// Shortest time from one sample of a made series to the next: a tick of the session's clock.
pub const MADE_PERIOD_MIN: Nanos<u64> = Nanos::new(1);
/// Longest time from one sample of a made series to the next: a day.
pub const MADE_PERIOD_MAX: Nanos<u64> = Nanos::new(86_400_000_000_000);
/// Most runs of made tracks open at once in a session.
pub const MADE_OPEN_MAX: usize = 32;

/// A track to make.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewTrack<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// How its items lie in time. A `Series` holds samples at a fixed pace, which `sampled` gives; values at times of
    /// their own are `Points`, or a `State` where each holds until the next.
    pub kind: TrackKind,
    /// The unit of its values, as a quantity of it is written: `V`; empty for texts and plain numbers.
    pub unit: MaxLen<&'i str, NAME_MAX>,
    /// When the samples of a `Series` are taken; `None` for a track of another kind.
    pub sampled: Option<Sampled<'i>>,
}

/// When the samples of a series are taken. `append_samples` fills it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Sampled<'i> {
    /// When its first sample is taken.
    pub start: SessionTime,
    /// The time from one sample to the next, kept exactly: `20 us`. Or how many there are in a second: `44.1 kHz`.
    pub period: AnyQuantity<'i>,
    /// How many values each sample holds, one per channel: 1 to [MADE_CHANNELS_MAX].
    pub channels: u16,
}

/// Tracks to make at once, on a run of their own.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewTracks<'i> {
    /// The tape they go on, by name; `None` takes the gathering tape.
    pub tape: Option<MaxLen<&'i str, TAPE_NAME_MAX>>,
    /// The tracks, at least one.
    pub tracks: MaxLen<RefVec<'i, NewTrack<'i>>, MADE_TRACKS_MAX>,
}

/// The value of an item appended to a track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum MadeValue<'i> {
    /// A number with its unit, which converts to the track's.
    Quantity(AnyQuantity<'i>),
    /// A text, for a track of events or states.
    Text(MaxLen<&'i str, VALUE_TEXT_MAX>),
}

/// An item to append.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct MadeItem<'i> {
    /// When it starts, at or after the track's last item.
    pub at: SessionTime,
    /// When it ends, on a track of spans.
    pub end: Option<SessionTime>,
    /// Its value.
    pub value: MadeValue<'i>,
}

/// A track that was appended to.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Appended {
    /// The track.
    pub track: TrackRef,
    /// How many items it holds now: of a series its samples, each one with all its channels.
    pub items: Count<Item, u64>,
}
