//! A project's own colour (PLAT-8): a user item of the project, an index into the host's palette, that bands its
//! tab and, through eventfull's project colours (TRK-22), its lanes' heads and source badge.
//!
//! The item is about the whole project, without anchors; one item per project, put again when the colour changes.
//! The payload is a [`ProjectColour`] in `shrink_wrap` bytes.

use ww_api::prelude::*;
use ww_si::Index;
use ww_si::units::Entry;

/// The type's path in [`ITEMS_CRATE`](crate::ITEMS_CRATE): `sw_items::ProjectColour`.
pub const PROJECT_COLOUR_PATH: &str = "ProjectColour";

/// A project's colour, as it stores it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ProjectColour {
    /// Its entry of the host's palette.
    pub index: Index<Entry, u8>,
}
