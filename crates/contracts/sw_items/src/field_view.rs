//! Fields of tracks that a person or an agent put into a view (TL-383): user items of the project, about the whole project,
//! without anchors. A [FieldLane] is a lane of the timeline that draws one field or several of one unit, a [FieldOnAxis] the
//! field that an axis of an XY view takes in place of its channel.
//!
//! The payloads are `shrink_wrap` bytes. Taking a field away puts the item again without it, or deletes it.

#[cfg(feature = "std")]
use crate::item;
use eventfull_core::{RunId, TrackId};
use ww_api::prelude::*;

/// The path of a [FieldLane] in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const FIELD_LANE_PATH: &str = "field_view::FieldLane";
/// The path of a [FieldOnAxis] in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const FIELD_ON_AXIS_PATH: &str = "field_view::FieldOnAxis";

/// Longest path of a field, in bytes.
pub const FIELD_VIEW_PATH_MAX: usize = 512;
/// Most fields of one lane.
pub const LANE_FIELDS_MAX: usize = 8;

/// A field of the items of a track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackField<'i> {
    /// The track, in every run that has it.
    pub track: TrackId,
    /// The names from the item down, joined by dots; empty for an item that is the value itself.
    pub path: MaxLen<&'i str, FIELD_VIEW_PATH_MAX>,
}

/// A lane that draws fields of tracks, as the project stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FieldLane<'i> {
    /// What it draws, the first below the others; never empty.
    pub fields: MaxLen<RefVec<'i, TrackField<'i>>, LANE_FIELDS_MAX>,
}

/// A channel of a series, as an XY view is bound to it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct BoundChannel {
    /// The run the track is in.
    pub run: RunId,
    /// The series track.
    pub track: TrackId,
    /// The channel, from 0.
    pub channel: u16,
}

/// A field on an axis of an XY view, as the project stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FieldOnAxis<'i> {
    /// The channel the view is bound to across.
    pub x: BoundChannel,
    /// The channel it is bound to up.
    pub y: BoundChannel,
    /// Whether the field is on the axis up, not on the one across.
    pub is_up: bool,
    /// The field.
    pub field: TrackField<'i>,
}

/// The lane that the item `value` of type `path` of `krate` holds; none for an item of another type, or one that does not read.
#[cfg(feature = "std")]
pub fn read_lane(krate: &str, path: &str, value: &[u8]) -> Option<FieldLaneOwned> {
    item::read(FIELD_LANE_PATH, (krate, path), value)
}

/// The axis that the item `value` of type `path` of `krate` holds; none for an item of another type, or one that does not read.
#[cfg(feature = "std")]
pub fn read_axis(krate: &str, path: &str, value: &[u8]) -> Option<FieldOnAxisOwned> {
    item::read(FIELD_ON_AXIS_PATH, (krate, path), value)
}
