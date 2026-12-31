//! What a row of a digital lane is called (LA-4): a user item of the project per row that was named, about the whole
//! project, without anchors. It is put again when the row gets another name and deleted when it goes back to the name its
//! capture gave it.
//!
//! The payload is a [RowName] in `shrink_wrap` bytes.

#[cfg(feature = "std")]
use crate::item;
use eventfull_core::TrackId;
use ww_api::prelude::*;
use ww_si::Index;
use ww_si::units::Channel;

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const ROW_NAME_PATH: &str = "row_name::RowName";

/// Longest name of a row, in bytes: that of a line of a capture.
pub const ROW_NAME_MAX: usize = crate::logic::LOGIC_NAME_MAX;

/// The name given to a row of a digital lane, as the project stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct RowName<'i> {
    /// The track of the lane, in every run that has it.
    pub track: TrackId,
    /// The channel of the track the row shows, from 0.
    pub channel: Index<Channel, u16>,
    /// What it is called; never blank.
    pub name: MaxLen<&'i str, ROW_NAME_MAX>,
}

/// The name that the item `value` of type `path` of `krate` holds; none for an item of another type, or one that does not read.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<RowNameOwned> {
    item::read(ROW_NAME_PATH, (krate, path), value)
}
