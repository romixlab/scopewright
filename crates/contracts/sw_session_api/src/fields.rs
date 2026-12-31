//! `session.fields`: any field of a track put into a lane, over another one, or on an axis of an XY view (TL-383).

use crate::SessionError;
#[cfg(feature = "std")]
use sw_api_types::FieldRefOwned;
use sw_api_types::{EntryRef, FieldRef, TRACK_FIELD_PATH_MAX, TrackId, TrackPair};
use ww_api::prelude::*;

/// Most fields of one track that [FieldsApi::of_track] tells of.
pub const TRACK_FIELDS_MAX: usize = 256;
/// Most lanes of fields in a project.
pub const FIELD_LANES_MAX: usize = 64;
/// Most axes of XY views with a field in a project.
pub const FIELD_AXES_MAX: usize = 64;
/// Most fields drawn over each other in one lane.
pub const FIELDS_OVER_MAX: usize = 8;
/// Longest unit of a field, in bytes.
pub const FIELD_UNIT_MAX: usize = 64;

/// The fields put into views of the caller's session. Dragging a field by its name does the same. A lane or an axis is a
/// view: the project keeps the tracks as they are, and no decoder runs. Each change is one step of undo.
#[ww_trait(local = "Fields")]
pub trait FieldsApi {
    /// The fields of `track` that a lane can show: those its items have, by path.
    #[effect(read)]
    fn of_track(track: TrackId) -> Result<MaxLen<RefVec<'i, TrackFieldInfo<'i>>, TRACK_FIELDS_MAX>, SessionError>;

    /// The lanes and the axes with fields put there.
    #[effect(read)]
    fn list() -> Result<FieldViews<'i>, SessionError>;

    /// Shows `field` on the timeline at `place` and returns the lane that draws it. A field drawn over another is a
    /// number of the same unit.
    #[effect(edit)]
    fn show(field: FieldRef<'i>, place: FieldPlace<'i>) -> Result<EntryRef, SessionError>;

    /// Takes the lane `lane` of fields away; the tracks stay.
    #[effect(edit)]
    fn remove_lane(lane: EntryRef) -> Result<(), SessionError>;

    /// Puts `field`, a number, on `axis` of the XY views bound to `view`, in place of what the axis shows.
    #[effect(edit)]
    fn put_on_axis(view: TrackPair, axis: XyAxis, field: FieldRef<'i>) -> Result<(), SessionError>;

    /// Shows the channel that the XY views bound to `view` were opened with on `axis` again.
    #[effect(edit)]
    fn clear_axis(view: TrackPair, axis: XyAxis) -> Result<(), SessionError>;
}

/// Where a field goes on the timeline.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum FieldPlace<'i> {
    /// Into a lane of its own.
    NewLane,
    /// Over the fields that this lane of [FieldsApi::list] draws.
    Over(EntryRef),
    /// Into a new lane, over this field: a graph the timeline draws by itself stays as it is.
    With(FieldRef<'i>),
}

/// An axis of an XY view.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum XyAxis {
    /// The one across.
    X,
    /// The one up.
    Y,
}

/// What a field shows as.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum FieldShows {
    /// A graph: it goes over a field of its unit and on an axis too.
    Number,
    /// Bands with a state, a text or an error: it has a lane of its own alone.
    Words,
}

/// A field of the items of a track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackFieldInfo<'i> {
    /// Its path, as [FieldRef::Track] takes it.
    pub path: MaxLen<&'i str, TRACK_FIELD_PATH_MAX>,
    /// The unit of a number; empty without one.
    pub unit: MaxLen<&'i str, FIELD_UNIT_MAX>,
    /// What it shows as.
    pub shows: FieldShows,
}

/// The fields put into views.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FieldViews<'i> {
    /// The lanes, the oldest first.
    pub lanes: MaxLen<RefVec<'i, FieldLaneInfo<'i>>, FIELD_LANES_MAX>,
    /// The axes.
    pub axes: MaxLen<RefVec<'i, FieldAxisInfo<'i>>, FIELD_AXES_MAX>,
}

/// A lane of fields.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FieldLaneInfo<'i> {
    /// Its number, for the other commands.
    pub lane: EntryRef,
    /// What it draws.
    pub fields: MaxLen<RefVec<'i, FieldRef<'i>>, FIELDS_OVER_MAX>,
}

/// An axis with a field.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FieldAxisInfo<'i> {
    /// What the XY view is bound to.
    pub view: TrackPair,
    /// The axis.
    pub axis: XyAxis,
    /// The field on it.
    pub field: FieldRef<'i>,
}

/// `Fields`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Fields, FieldsDyn};
