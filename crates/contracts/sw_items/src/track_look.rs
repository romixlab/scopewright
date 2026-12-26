//! Which script shows the items of a track (SCR-12): a user item of the project per track that has one, about the whole
//! project, without anchors. It is put again when another script is chosen and deleted when the track goes back to its plain
//! fields.
//!
//! The payload is a [TrackLook] in `shrink_wrap` bytes. A project comes from anyone: the item only names a script, which waits
//! for a first Run as any other that came with a project.

use eventfull_core::TrackId;
use ww_api::prelude::*;

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const TRACK_LOOK_PATH: &str = "track_look::TrackLook";

/// The script chosen for a track, as the project stores it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct TrackLook {
    /// The track, in every run that has it.
    pub track: TrackId,
    /// The number of the script in the project ([StoredScript::id](crate::project_script::StoredScript::id)).
    pub script: u32,
}

/// The choice that the item `value` of type `path` of `krate` holds; none for an item of another type, or one that does not read.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<TrackLook> {
    use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
    if krate != crate::ITEMS_CRATE || path != TRACK_LOOK_PATH {
        return None;
    }
    TrackLook::from_ww_bytes_owned(value).ok()
}
