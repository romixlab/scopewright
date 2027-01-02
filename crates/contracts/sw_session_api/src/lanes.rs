//! `session.lanes`: the order and size of the lanes of the timeline, and which of them show and are pinned (TL-389).

use crate::SessionError;
use sw_api_types::TrackId;
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// Most lanes [LanesApi::list] tells of and [LanesApi::place] takes.
pub const LANES_ARRANGED_MAX: usize = 1_024;
/// Longest name of a lane, in bytes: a longer one is cut.
pub const LANE_NAME_MAX: usize = 256;
/// The least size of a lane across the time axis, as far as a drag of its edge goes.
pub const LANE_SIZE_MIN: LanePoints = LanePoints(16);
/// The largest size of a lane across the time axis.
pub const LANE_SIZE_MAX: LanePoints = LanePoints(4_096);

/// How the lanes of the timeline are arranged in the caller's session. An edit is kept in the layout of the project and shows at
/// once in every open timeline of it. It counts as a drag of a lane does, so undo does not take it back: [Self::list] tells how the
/// lanes were, to set them so again.
///
/// Each command takes the track of a lane, as `capture.tracks` tells it. Which parts of a struct have a lane is chosen with
/// `session.splits`. In a comparison the lanes that the projects have of one track go together.
#[ww_trait(local = "Lanes")]
pub trait LanesApi {
    /// The lanes from the first to the last, the pinned ones before the others, hidden ones included.
    #[effect(read)]
    fn list() -> Result<LaneArrangement<'i>, SessionError>;

    /// Puts the lanes of `tracks`, in this order, to `at`. The other lanes keep their order. All lanes of `list` given with `First`
    /// put back an earlier order. Lanes of one group stay together, where the first of them is.
    #[effect(edit)]
    fn place(tracks: MaxLen<RefVec<'i, TrackId>, LANES_ARRANGED_MAX>, at: LanePlace) -> Result<(), SessionError>;

    /// Makes the lane of `track` `size` across the time axis: its height while time runs across, its width while time runs down. From
    /// [LANE_SIZE_MIN] to [LANE_SIZE_MAX]; `None` gives it its own size again.
    #[effect(edit)]
    fn size(track: TrackId, size: Option<LanePoints>) -> Result<(), SessionError>;

    /// Shows the lane of `track`, or hides it. Its data stays, and the menu of the timeline lists it among the hidden ones.
    #[effect(edit)]
    fn show(track: TrackId, shows: bool) -> Result<(), SessionError>;

    /// Pins the lane of `track` before the others, where it stays while they scroll, or lets it go.
    #[effect(edit)]
    fn pin(track: TrackId, pinned: bool) -> Result<(), SessionError>;
}

/// A size on screen, in points.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord))]
pub struct LanePoints(pub u16);

/// Where lanes are put.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum LanePlace {
    /// Before every other lane. A lane stays in its group and under the lane it was made from, and a pinned one stays pinned.
    First,
    /// After every other lane, otherwise as [Self::First].
    Last,
    /// Just before the lane of `track`, in the group of that lane, pinned if it is.
    Before {
        /// The track of that lane.
        track: TrackId,
    },
    /// Just after the lane of `track` and the lanes under it, in the group of that lane, pinned if it is.
    After {
        /// The track of that lane.
        track: TrackId,
    },
}

/// How the lanes are arranged.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LaneArrangement<'i> {
    /// The lanes, from the first to the last.
    pub lanes: MaxLen<RefVec<'i, ArrangedLane<'i>>, LANES_ARRANGED_MAX>,
    /// How many more there are.
    pub left_out: Count<Item, u32>,
}

/// A lane of the timeline.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ArrangedLane<'i> {
    /// Its track.
    pub track: TrackId,
    /// What its head says.
    pub name: MaxLen<&'i str, LANE_NAME_MAX>,
    /// What it is a lane of.
    pub kind: ArrangedKind,
    /// The size set across the time axis; `None` is its own.
    pub size: Option<LanePoints>,
    /// Whether it shows.
    pub shows: bool,
    /// Whether it is pinned.
    pub pinned: bool,
}

/// What a lane is of.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum ArrangedKind {
    /// A track.
    Track,
    /// The lines of a logic recording, a row each.
    Logic,
    /// The signals of a recording with scopes or buses, each in a lane of its own after all others. No command arranges these.
    Signals,
}

/// `Lanes`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Lanes, LanesDyn};
