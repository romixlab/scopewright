//! `session.splits`: which lanes a track of structs, enums and arrays splits into on the timeline (TL-381).

use crate::SessionError;
use sw_api_types::TrackId;
use ww_api::prelude::*;

/// Most parts of one track, with a lane or without, that [SplitsApi::read] tells of.
pub const SPLIT_PARTS_MAX: usize = 256;
/// Longest path of a part, in bytes.
pub const SPLIT_PATH_MAX: usize = 512;
/// Longest description of a part, in bytes.
pub const SPLIT_ABOUT_MAX: usize = 1_000;
/// Longest unit of a part, in bytes.
pub const SPLIT_UNIT_MAX: usize = 64;

/// How the items of a track split into lanes in the caller's session. The timeline draws a lane per number, enum and bool
/// of the type of the items; the project keeps one track. A track shown by a look or a decoder of the app is not split.
#[ww_trait(local = "Splits")]
pub trait SplitsApi {
    /// The parts of the type of `track`: those with a lane, whether each shows, and those without one, each with why.
    /// Both lists are empty for a track that is not split.
    #[effect(read)]
    fn read(track: TrackId) -> Result<TrackSplitInfo<'i>, SessionError>;

    /// Shows the lanes that `choice` names and hides the others, in every run of `track`. Kept in the layout of the
    /// project, as a lane hidden from its menu is, so undo does not take it back: choose again.
    #[effect(edit)]
    fn choose(track: TrackId, choice: SplitChoice<'i>) -> Result<(), SessionError>;
}

/// Which lanes of a split track show beside the lane of its items.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum SplitChoice<'i> {
    /// Every one.
    All,
    /// Those of the parts named.
    Only {
        /// Their paths, as [SplitsApi::read] tells them.
        paths: MaxLen<RefVec<'i, MaxLen<&'i str, SPLIT_PATH_MAX>>, SPLIT_PARTS_MAX>,
    },
    /// None: the lane of the items alone.
    Items,
}

/// How a track splits.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackSplitInfo<'i> {
    /// The parts with a lane, in the order of the type.
    pub parts: MaxLen<RefVec<'i, SplitPartInfo<'i>>, SPLIT_PARTS_MAX>,
    /// The parts that show in the card of an item only.
    pub left_out: MaxLen<RefVec<'i, SplitLeftOut<'i>>, SPLIT_PARTS_MAX>,
}

/// A part of the type of the items, with a lane of its own.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SplitPartInfo<'i> {
    /// Its names from the item down, joined by dots: `drive.Speed.rpm`, `cells.0`.
    pub path: MaxLen<&'i str, SPLIT_PATH_MAX>,
    /// What the type says of it; empty where it says nothing.
    pub about: MaxLen<&'i str, SPLIT_ABOUT_MAX>,
    /// The unit of a number; empty without one.
    pub unit: MaxLen<&'i str, SPLIT_UNIT_MAX>,
    /// What its lane shows.
    pub kind: SplitKind,
    /// Whether its lane shows.
    pub shows: bool,
}

/// What the lane of a part shows.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SplitKind {
    /// A graph of a number. It is empty, never zero, where an item does not have the number.
    Number,
    /// The name of an enum's variant, or whether a bool is set.
    State,
    /// A text.
    Text,
    /// A mark at each item that holds an error.
    Errors,
}

/// A part of the type of the items without a lane.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SplitLeftOut<'i> {
    /// Its path.
    pub path: MaxLen<&'i str, SPLIT_PATH_MAX>,
    /// Why it has none.
    pub why: SplitWhy,
}

/// Why a part has no lane.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SplitWhy {
    /// It is nested too deep.
    TooDeep,
    /// The track has the most lanes already.
    TooMany,
    /// It is a list, or an array of more than 8 places.
    Long,
    /// No lane shows its type, or the file does not define it.
    NoLane,
}

/// `Splits`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Splits, SplitsDyn};
