//! Which script shows the items of a track (SCR-12): a user item of the project per track that has one. A choice is an entry
//! of the actor who made it, and undoes like one.

use crate::item::item;
use crate::items::{Editor, ItemError, edit_call, new_item};
use crate::tapes::Tapes;
use std::collections::BTreeMap;
use sw_api_types::eventfull_core::{CallOwned, DeleteItem, EntryRef, ItemEditOwned, ProjectState, TypedItemOwned};
use sw_api_types::{LookupError, TrackId};
use sw_items::track_look::{self, TRACK_LOOK_PATH, TrackLook};
use ww_api::prelude::SerializeShrinkWrapOwned as _;

impl Tapes {
    /// The number of the script chosen for each track that has one.
    pub fn looks(&self) -> BTreeMap<TrackId, u32> {
        // the newest of a track wins, where two copies of a project were brought together
        let store = self.captures().store();
        choices(&store.project().state()).map(|(_, look)| (look.track, look.script)).collect()
    }

    /// Has the script of number `script` show the items of `track`, in place of the one that did.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn choose_look(&mut self, by: Editor<'_>, track: TrackId, script: u32) -> Result<EntryRef, ItemError> {
        let value = TrackLook { track, script }.to_ww_bytes_owned().map_err(ItemError::Encode)?;
        let payload = TypedItemOwned { ty: sw_items::type_ref_owned(TRACK_LOOK_PATH), value };
        self.edit(by, |model, at| {
            let mut had = items_of(&model.state, track);
            match had.pop() {
                None => new_item(at, Vec::new(), None, payload),
                Some(id) => {
                    let put = ItemEditOwned::Put(item(id, payload));
                    edit_call(core::iter::once(put).chain(had.into_iter().map(deleted)).collect())
                }
            }
        })
    }

    /// Shows the items of `track` by their plain fields again.
    ///
    /// # Errors
    ///
    /// [LookupError::UnknownEntry] when no script is chosen for it, and whatever the store refuses the entry for.
    pub fn clear_look(&mut self, by: Editor<'_>, track: TrackId) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _at| -> Result<CallOwned, ItemError> {
            let had = items_of(&model.state, track);
            if had.is_empty() {
                return Err(ItemError::Lookup(LookupError::UnknownEntry));
            }
            edit_call(had.into_iter().map(deleted).collect())
        })
    }
}

fn deleted(id: EntryRef) -> ItemEditOwned {
    ItemEditOwned::Delete(DeleteItem { id })
}

/// The choices the project of `state` holds with their items, the oldest first.
fn choices(state: &ProjectState) -> impl Iterator<Item = (EntryRef, TrackLook)> {
    state.items.iter().filter_map(|(id, item)| {
        let TypedItemOwned { ty, value } = &item.payload;
        track_look::read(&ty.krate.crate_id, &ty.path, value).map(|look| (*id, look))
    })
}

/// The items that hold a choice for `track`, the oldest first.
fn items_of(state: &ProjectState, track: TrackId) -> Vec<EntryRef> {
    choices(state).filter(|(_, look)| look.track == track).map(|(id, _)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{at, clock, doer};
    use std::path::Path;
    use sw_api_types::ActorId;
    use sw_capture::Captures;

    const ANNA: ActorId = ActorId(1);
    const AGENT: ActorId = ActorId(2);
    const GPS: TrackId = TrackId(7);
    const BUS: TrackId = TrackId(8);

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    /// The session number `session` on the project file at `path`.
    fn on(path: &Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    fn by(actor: ActorId) -> Editor<'static> {
        Editor { actor, doer: doer("someone"), now: at(100) }
    }

    fn chosen(tapes: &Tapes) -> Vec<(TrackId, u32)> {
        tapes.looks().into_iter().collect()
    }

    #[test]
    fn a_choice_opens_again_with_the_project() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let path = folder.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        assert!(chosen(&tapes).is_empty(), "plain fields until a script is chosen");
        tapes.choose_look(by(AGENT), GPS, 3).expect("chosen");
        tapes.choose_look(by(AGENT), BUS, 3).expect("chosen");
        assert!(tapes.unstored(), "a choice is an unsaved change");
        drop(tapes);
        assert_eq!(chosen(&on(&path, 2)), [(GPS, 3), (BUS, 3)]);
    }

    #[test]
    fn a_track_has_one_choice_and_its_actor_undoes_it() {
        let mut tapes = tapes();
        tapes.choose_look(by(ANNA), GPS, 3).expect("chosen");
        tapes.choose_look(by(ANNA), GPS, 4).expect("another");
        assert_eq!(chosen(&tapes), [(GPS, 4)], "in place of the first");
        assert!(tapes.undo(by(AGENT)).is_err(), "the agent did nothing to undo");
        tapes.undo(by(ANNA)).expect("the second choice");
        assert_eq!(chosen(&tapes), [(GPS, 3)]);
        tapes.clear_look(by(ANNA), GPS).expect("cleared");
        assert!(chosen(&tapes).is_empty(), "plain fields again");
        tapes.undo(by(ANNA)).expect("the clearing");
        assert_eq!(chosen(&tapes), [(GPS, 3)], "back");
    }

    #[test]
    fn a_track_without_a_choice_is_not_cleared() {
        let mut tapes = tapes();
        tapes.choose_look(by(ANNA), GPS, 3).expect("chosen");
        let refused = tapes.clear_look(by(ANNA), BUS);
        assert!(matches!(refused, Err(ItemError::Lookup(LookupError::UnknownEntry))), "refused: {refused:?}");
        assert_eq!(chosen(&tapes), [(GPS, 3)]);
    }
}
