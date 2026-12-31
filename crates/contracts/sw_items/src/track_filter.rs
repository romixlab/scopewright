//! The filter of a track's lane (TL-380): a user item of the project per track that has one, about the whole project, without
//! anchors. It is put again when its text changes and deleted when the filter is taken off.
//!
//! The payload is a [TrackFilter] in `shrink_wrap` bytes: the text alone. What matches is never kept, it is judged again
//! once the project is opened.

#[cfg(feature = "std")]
use crate::item;
use eventfull_core::TrackId;
use ww_api::prelude::*;

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const TRACK_FILTER_PATH: &str = "track_filter::TrackFilter";

/// Longest text of a filter, in bytes.
pub const TRACK_FILTER_MAX: usize = 1_024;

/// The filter of a track's lane, as the project stores it.
// spirit-level: allow(dead-pub) the wire type that defines the value; std code takes its generated TrackFilterOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackFilter<'i> {
    /// The track, in every run that has it.
    pub track: TrackId,
    /// The filter, as a person writes it.
    pub text: MaxLen<&'i str, TRACK_FILTER_MAX>,
}

/// The filter that the item `value` of type `path` of `krate` holds; none for an item of another type, or one that does not
/// read.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<TrackFilterOwned> {
    item::read(TRACK_FILTER_PATH, (krate, path), value)
}
