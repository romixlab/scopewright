//! How a table of a project was made from a recorded track (DATA-7): the application item of the record of its run, so it
//! stays with the rows when the table moves, is copied or is saved with the project.
//!
//! The payload is a [DerivedTable] in `shrink_wrap` bytes. It says all that makes the table again, and which recordings
//! showed on the track as it was made: a later look compares them with those that show now.

use eventfull_core::{RunId, TrackId};
use ww_api::prelude::*;
use ww_si::units::{Item, Sample};
use ww_si::{Count, Nanos};

/// The path of [DerivedTable] in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const DERIVED_TABLE_PATH: &str = "derived_table::DerivedTable";

/// Longest path of a field, in bytes.
pub const DERIVED_FIELD_MAX: usize = 128;
/// Most fields a table of events names.
pub const DERIVED_FIELDS_MAX: usize = 64;
/// Most stretches of recordings kept; more are counted.
pub const DERIVED_SHOWN_MAX: usize = 64;

/// How a table came to be that was made from a track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct DerivedTable<'i> {
    /// The run that was named with the track.
    pub run: RunId,
    /// The track.
    pub track: TrackId,
    /// Where its span begins, from the zero of the session.
    pub start: Nanos<i64>,
    /// Where its span ends, from the same zero.
    pub end: Nanos<i64>,
    /// Whether all of the track was asked for: made again, it takes all there is by then.
    pub is_whole: bool,
    /// What a time on the track's clock takes to be one of the session.
    pub shift: Nanos<i64>,
    /// What was made of it.
    pub what: DerivedWhat<'i>,
    /// The recordings that showed over the span, in order of time, on the track's clock.
    pub shown: MaxLen<RefVec<'i, DerivedShown>, DERIVED_SHOWN_MAX>,
    /// How many stretches come after these.
    pub shown_left_out: Count<Item, u32>,
}

/// A stretch of a track that one recording gave.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct DerivedShown {
    /// The recording's run.
    pub run: RunId,
    /// Its first time there, on the track's clock.
    pub first: Nanos<i64>,
    /// Its last time there.
    pub last: Nanos<i64>,
}

/// What a table was made of.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum DerivedWhat<'i> {
    /// A row per event.
    Events {
        /// The fields; none for all.
        fields: MaxLen<RefVec<'i, MaxLen<&'i str, DERIVED_FIELD_MAX>>, DERIVED_FIELDS_MAX>,
    },
    /// A row per sample.
    Samples,
    /// A row per bin of the numbers.
    Histogram {
        /// The field; `None` for a series.
        field: Option<MaxLen<&'i str, DERIVED_FIELD_MAX>>,
        /// The bins asked for.
        bins: Count<Item, u32>,
    },
    /// A row per frequency.
    Spectrum {
        /// The samples of each transform.
        size: Count<Sample, u32>,
        /// The window over them.
        window: DerivedWindow,
    },
}

/// The window over the samples of a transform.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum DerivedWindow {
    /// Every coefficient 1.
    Rectangular,
    /// Hann.
    Hann,
    /// Four-term Blackman-Harris.
    BlackmanHarris,
}
