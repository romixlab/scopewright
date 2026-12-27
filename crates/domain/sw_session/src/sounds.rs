//! Which sound tracks the timeline mutes and solos (FILE-19), kept in the project as its timeline's layout is: an entry
//! of the app's, never an undo step and no unsaved change.

use crate::item::{item_of, put_payload};
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::TypedItemOwned;
use sw_api_types::{TRACKS_SHOWN_MAX, TrackRef};
use sw_items::ITEMS_CRATE;
use sw_items::sound_choice::{self, CHOSEN_TRACKS_MAX, ChosenTrack, SOUND_CHOICE_PATH, SoundChoiceOwned};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

const _: () = assert!(CHOSEN_TRACKS_MAX == TRACKS_SHOWN_MAX, "the project's item holds any choice the commands take");

/// Tracks of the view, as a command takes them.
pub(crate) type Tracks = MaxLen<Vec<TrackRef>, TRACKS_SHOWN_MAX>;

/// The sound tracks muted and soloed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundsChosen {
    /// The tracks that are silent.
    pub muted: Tracks,
    /// The tracks heard alone; with none, every track that is not muted is heard.
    pub soloed: Tracks,
}

impl Default for SoundsChosen {
    fn default() -> Self {
        let none = || MaxLen::new(Vec::new()).expect("an empty list is within any limit");
        Self { muted: none(), soloed: none() }
    }
}

impl Tapes {
    /// The tracks this project mutes and solos; none for a project without that choice, or with one that does not read.
    pub fn sounds_chosen(&self) -> SoundsChosen {
        let state = self.captures().store().project().state();
        let kept = item_of(&state, ITEMS_CRATE, SOUND_CHOICE_PATH);
        let kept = kept.and_then(|(_, value)| sound_choice::read(ITEMS_CRATE, SOUND_CHOICE_PATH, &value));
        let tracks = |chosen: &[ChosenTrack]| {
            let tracks = chosen.iter().map(|chosen| TrackRef { run: chosen.run, track: chosen.track });
            MaxLen::new(tracks.collect()).expect("the item holds no more than the view")
        };
        kept.map_or_else(SoundsChosen::default, |kept| SoundsChosen {
            muted: tracks(&kept.muted),
            soloed: tracks(&kept.soloed),
        })
    }

    /// Keeps `chosen` in the project.
    ///
    /// # Errors
    ///
    /// [TapeError] when the project refuses the item.
    pub fn keep_sounds(&mut self, chosen: &SoundsChosen) -> Result<(), TapeError> {
        let tracks = |tracks: &Tracks| {
            let tracks = tracks.iter().map(|track| ChosenTrack { run: track.run, track: track.track });
            MaxLen::new(tracks.collect()).expect("the view holds no more than the item")
        };
        let item = SoundChoiceOwned {
            muted: tracks(&chosen.muted),
            soloed: tracks(&chosen.soloed),
        };
        let value = item.to_ww_bytes_owned().map_err(TapeError::Encode)?;
        let ty = sw_items::type_ref_owned(SOUND_CHOICE_PATH);
        let had = item_of(&self.captures().store().project().state(), ITEMS_CRATE, SOUND_CHOICE_PATH).map(|(id, _)| id);
        put_payload(self.captures(), had, TypedItemOwned { ty, value })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::clock;
    use sw_api_types::{RunId, TrackId};
    use sw_capture::Captures;

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    fn tracks(ids: &[u64]) -> Tracks {
        let run = RunId { record: [1; 16], nonce: 1 };
        MaxLen::new(ids.iter().map(|id| TrackRef { run, track: TrackId(*id) }).collect()).expect("few")
    }

    #[test]
    fn a_choice_is_kept_whole_and_is_no_unsaved_change() {
        let mut tapes = tapes();
        assert_eq!(tapes.sounds_chosen(), SoundsChosen::default(), "a project without one, as an old file is");
        let first = SoundsChosen { muted: tracks(&[1, 2]), soloed: tracks(&[3]) };
        tapes.keep_sounds(&first).expect("kept");
        assert_eq!(tapes.sounds_chosen(), first);
        let second = SoundsChosen { muted: tracks(&[]), soloed: tracks(&[2]) };
        tapes.keep_sounds(&second).expect("kept");
        assert_eq!(tapes.sounds_chosen(), second, "in place of the one before");
        assert!(!tapes.unstored(), "the project has no unsaved change");
        assert_eq!(tapes.captures().store().project().state().items.len(), 1, "one item, put again");
    }
}
