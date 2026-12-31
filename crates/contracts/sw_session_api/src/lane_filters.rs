//! `session.lane_filters`: the filter of a lane, which dims what does not match (TL-380).

use crate::SessionError;
use sw_api_types::TrackId;
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Longest text of a filter, in bytes.
pub const LANE_FILTER_MAX: usize = 1_024;
/// Most lanes of a project with a filter.
pub const LANE_FILTERS_MAX: usize = 32;
/// Most fields [LaneFiltersApi::fields] tells of.
pub const LANE_FILTER_FIELDS_MAX: usize = 256;
/// Most examples [LaneFiltersApi::fields] gives.
pub const LANE_FILTER_EXAMPLES_MAX: usize = 8;
/// Longest name of a field a filter takes.
pub const LANE_FILTER_NAME_MAX: usize = 256;
/// Longest text about a field, and longest reason of a [LaneFilterInfo].
pub const LANE_FILTER_WHY_MAX: usize = 1_000;

/// The filters of the lanes of the caller's session. What matches is drawn as it is, the rest of the lane is dimmed. It makes no
/// track: `session.analyses.start` makes one of the matches alone.
///
/// A filter is one expression over the fields of an item: `id == 0x123 && EngineSpeed > 3000`, `port in [80, 443]`,
/// `!extended`. Packets also take the display filters of the packets panel, such as `tcp.port == 443 or dns`.
#[ww_trait(local = "LaneFilters")]
pub trait LaneFiltersApi {
    /// The filters there are, each with how many items match so far. Judging runs in the background: ask again until
    /// `is_final`.
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, LaneFilterInfo<'i>>, LANE_FILTERS_MAX>, SessionError>;

    /// The fields that a filter of `track` may name, with examples. Refused, with the reason, for a track that takes no filter.
    #[effect(read)]
    fn fields(track: TrackId) -> Result<LaneFilterFields<'i>, SessionError>;

    /// Filters the lane of `track` by `text`, in place of the filter it had. A text that is no filter is refused with the
    /// place in it, and the lane stays as it was. Kept with the project, and undone as any edit.
    #[effect(edit)]
    fn set(track: TrackId, text: MaxLen<&str, LANE_FILTER_MAX>) -> Result<(), SessionError>;

    /// Takes the filter off the lane of `track`. Undone as any edit.
    #[effect(edit)]
    fn clear(track: TrackId) -> Result<(), SessionError>;
}

/// The filter of a lane.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LaneFilterInfo<'i> {
    /// The track.
    pub track: TrackId,
    /// Its text.
    pub text: MaxLen<&'i str, LANE_FILTER_MAX>,
    /// What was judged so far; `None` before the first items were.
    pub count: Option<LaneFilterCount>,
    /// Whether a part of it runs as a script for the items that its other parts do not settle, which takes far longer.
    pub is_slow: bool,
    /// Why it judges nothing, with the lane drawn as without a filter; `None` while it works.
    pub fault: Option<MaxLen<&'i str, LANE_FILTER_WHY_MAX>>,
}

/// How much of a lane matches.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum LaneFilterCount {
    /// Of a lane of items.
    Items {
        /// The items that match.
        matches: Count<Item, u64>,
        /// The items judged.
        judged: Count<Item, u64>,
        /// Of them, the items that do not read, which never match.
        unread: Count<Item, u64>,
        /// Whether every item there is now is judged.
        is_final: bool,
    },
    /// Of a lane of samples.
    Stretches {
        /// The stretches that match.
        matches: Count<Item, u64>,
        /// The time judged.
        judged: Nanos<i64>,
        /// Whether all there is now is judged.
        is_final: bool,
    },
}

/// What a filter of a track may name.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LaneFilterFields<'i> {
    /// The fields, at most [LANE_FILTER_FIELDS_MAX].
    pub fields: MaxLen<RefVec<'i, LaneFilterField<'i>>, LANE_FILTER_FIELDS_MAX>,
    /// How many there are in all.
    pub total: Count<Item, u32>,
    /// Filters that this track takes.
    pub examples: MaxLen<RefVec<'i, MaxLen<&'i str, LANE_FILTER_MAX>>, LANE_FILTER_EXAMPLES_MAX>,
}

/// A field a filter may name.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LaneFilterField<'i> {
    /// Its name, as a filter writes it.
    pub name: MaxLen<&'i str, LANE_FILTER_NAME_MAX>,
    /// What it holds, with its unit; empty where nothing tells.
    pub about: MaxLen<&'i str, LANE_FILTER_WHY_MAX>,
}

/// `LaneFilters`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{LaneFilters, LaneFiltersDyn};
