//! Tables made from what was recorded: they name their source, and are made again when it changed.

use crate::entry::NOTE_MAX;
use sw_analyses_api::FIELD_PATH_MAX;
#[cfg(feature = "std")]
use sw_api_types::DataPathOwned;
use sw_api_types::{DataPath, TimeRange, TrackRef};
use sw_session_api::SpectrumWindow;
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::{Item, Sample};

/// Most fields of a table of events.
pub const DERIVED_FIELDS_MAX: usize = 64;

/// What a table is made of.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum DeriveWhat<'i> {
    /// A row per event, its time first, then a column per field.
    Events {
        /// The fields, their parts joined by dots as `capture.fields` lists them; none for all.
        fields: MaxLen<RefVec<'i, MaxLen<&'i str, FIELD_PATH_MAX>>, DERIVED_FIELDS_MAX>,
    },
    /// A row per sample of a series, its time first, then a column per channel.
    Samples,
    /// A row per bin of the numbers of a series, or of a field of events: its low edge, its high edge, how many fell in.
    Histogram {
        /// The field; `None` for a series.
        field: Option<MaxLen<&'i str, FIELD_PATH_MAX>>,
        /// The bins between the least and the most, at least 1.
        bins: Count<Item, u32>,
    },
    /// A row per frequency of a series, then a column per channel.
    Spectrum {
        /// The samples of each transform, a power of two.
        size: Count<Sample, u32>,
        /// The window over them.
        window: SpectrumWindow,
    },
}

/// A table to make from a track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewDerived<'i> {
    /// Its path, under `data/`.
    pub path: DataPath<'i>,
    /// The track.
    pub track: TrackRef,
    /// The span; `None` for all of the track.
    pub range: Option<TimeRange>,
    /// What of it.
    pub what: DeriveWhat<'i>,
    /// Its note; empty for none.
    pub note: MaxLen<&'i str, NOTE_MAX>,
    /// Take the place of what lies there, which stays as an older version; off, a path in use is refused.
    pub replace: bool,
}
