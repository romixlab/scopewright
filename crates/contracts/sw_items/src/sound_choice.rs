//! Which sound tracks of a project are muted and which soloed (FILE-19): a user item of the project, about the whole
//! project, without anchors. One item per project, put again as the choice changes.
//!
//! The payload is a [SoundChoice] in `shrink_wrap` bytes. A project without the item mutes and solos none.

use eventfull_core::{RunId, TrackId};
use ww_api::prelude::*;

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const SOUND_CHOICE_PATH: &str = "sound_choice::SoundChoice";

/// Most tracks of each list.
pub const CHOSEN_TRACKS_MAX: usize = 64;

/// The tracks muted and soloed, as the project stores them.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SoundChoice<'i> {
    /// The tracks that are silent.
    pub muted: MaxLen<RefVec<'i, ChosenTrack>, CHOSEN_TRACKS_MAX>,
    /// The tracks heard alone; with none, every track that is not muted is heard.
    pub soloed: MaxLen<RefVec<'i, ChosenTrack>, CHOSEN_TRACKS_MAX>,
}

/// A track of a [SoundChoice]. It counts in every run on its lane.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ChosenTrack {
    /// The run it was named with.
    pub run: RunId,
    /// The track.
    pub track: TrackId,
}

/// The choice that the item `value` of type `path` of `krate` holds; none for an item of another type, or one that does not read.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<SoundChoiceOwned> {
    use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
    if krate != crate::ITEMS_CRATE || path != SOUND_CHOICE_PATH {
        return None;
    }
    SoundChoiceOwned::from_ww_bytes_owned(value).ok()
}
