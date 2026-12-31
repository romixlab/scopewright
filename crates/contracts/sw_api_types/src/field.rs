//! A field of a source: what a person drags by its name from one view to another (TL-383).

#[cfg(feature = "std")]
use crate::data::DataRefOwned;
use crate::{DataRef, TrackId};
use ww_api::prelude::*;

/// Longest path of a field in the items of a track, in bytes.
pub const TRACK_FIELD_PATH_MAX: usize = 512;
/// Longest name of a column a field names, in bytes.
pub const COLUMN_FIELD_NAME_MAX: usize = 1_024;

/// A field of a source, wherever its name is on screen.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq, Hash), ww_repr = unib32)]
pub enum FieldRef<'i> {
    /// A field of the items of a track, in every run that has the track.
    Track {
        /// The track.
        track: TrackId,
        /// Its names from the item down, joined by dots: `drive.Speed.rpm`, `cells.0`. Empty for the value itself: an
        /// item that is one, or the first channel of a series. The other channels of a series are `1`, `2` and on.
        path: MaxLen<&'i str, TRACK_FIELD_PATH_MAX>,
    },
    /// A column of a table.
    Column {
        /// The table.
        data: DataRef<'i>,
        /// The name of the column.
        column: MaxLen<&'i str, COLUMN_FIELD_NAME_MAX>,
    },
}
