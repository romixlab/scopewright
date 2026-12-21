//! A project's own layout (PLAT-8): a user item of the project, the layout file of the window that showed it at its
//! last save, so the project opens again with its tiles, tabs and widgets as they were.
//!
//! The item is about the whole project, without anchors; one item per project, put again at every save. The payload
//! is a [`ProjectLayout`] in `shrink_wrap` bytes; its file is a Scopewright layout file (`sw_layouts`), JSON with its
//! own format name and version.

use ww_api::prelude::*;

/// The type's path in [`ITEMS_CRATE`](crate::ITEMS_CRATE): `sw_items::ProjectLayout`.
pub const PROJECT_LAYOUT_PATH: &str = "ProjectLayout";

/// Most bytes of a project's layout file: the most a layout file holds.
pub const LAYOUT_FILE_MAX: usize = 1_048_576;

/// A project's layout, as it stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ProjectLayout<'i> {
    /// The layout file's bytes.
    pub file: MaxLen<RefVec<'i, u8>, LAYOUT_FILE_MAX>,
}
