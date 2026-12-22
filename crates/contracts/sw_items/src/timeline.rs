//! The layout of a project's timeline: a user item of the project, so its lanes open again in the order, sizes and
//! groups they were left in.
//!
//! The item is about the whole project, without anchors; one item per project, put again as the layout changes. A
//! comparison keeps its own as eventfull's `Layout` itself, which marks it as a comparison (PLAT-32).

use ww_api::prelude::*;

/// The type's path in [`ITEMS_CRATE`](crate::ITEMS_CRATE): `sw_items::TimelineLayout`.
pub const TIMELINE_LAYOUT_PATH: &str = "TimelineLayout";

/// Most bytes of a timeline's layout.
pub const TIMELINE_LAYOUT_MAX: usize = 65_536;

/// The layout of a project's timeline, as the project stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TimelineLayout<'i> {
    /// An eventfull `Layout`, shrink_wrap bytes, which carry their own evolution.
    pub layout: MaxLen<RefVec<'i, u8>, TIMELINE_LAYOUT_MAX>,
}
