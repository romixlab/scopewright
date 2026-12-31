//! What the rows of digital lanes are called (LA-4): a user item of the project per row that was named. A name is an entry
//! of the actor who gave it, and undoes like one.

use crate::item::item;
use crate::items::{Editor, ItemError, edit_call, new_item};
use crate::tapes::Tapes;
use std::collections::BTreeMap;
use sw_api_types::eventfull_core::{CallOwned, DeleteItem, EntryRef, ItemEditOwned, ProjectState, TypedItemOwned};
use sw_api_types::{LookupError, TrackId};
use sw_capture::Captures;
use sw_items::row_name::{self, ROW_NAME_MAX, ROW_NAME_PATH, RowNameOwned};
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::Index;
use ww_si::units::Channel;

/// A row of a digital lane: the lane's track and the channel of it that the row shows, from 0.
pub type RowAt = (TrackId, Index<Channel, u16>);

/// The name of each row that was given one in the project of `captures`.
pub fn row_names(captures: &Captures) -> BTreeMap<RowAt, String> {
    // the newest of a row wins, where two copies of a project were brought together
    names(&captures.store().project().state())
        .map(|(_, row)| ((row.track, row.channel), row.name.into_inner()))
        .collect()
}

impl Tapes {
    /// Calls the row `at` by `name`, in place of the name it was given before.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn name_row(&mut self, by: Editor<'_>, (track, channel): RowAt, name: MaxLen<String, ROW_NAME_MAX>) -> Result<EntryRef, ItemError> {
        let row = RowNameOwned { track, channel, name };
        let value = row.to_ww_bytes_owned().map_err(ItemError::Encode)?;
        let payload = TypedItemOwned { ty: sw_items::type_ref_owned(ROW_NAME_PATH), value };
        self.edit(by, |model, at| {
            let mut had = items_of(&model.state, (track, channel));
            match had.pop() {
                None => new_item(at, Vec::new(), None, payload),
                Some(id) => {
                    let put = ItemEditOwned::Put(item(id, payload));
                    edit_call(core::iter::once(put).chain(had.into_iter().map(deleted)).collect())
                }
            }
        })
    }

    /// Takes the name given to the row `at` away, so that it has that of its capture again.
    ///
    /// # Errors
    ///
    /// [LookupError::UnknownEntry] when it was given none, and whatever the store refuses the entry for.
    pub fn unname_row(&mut self, by: Editor<'_>, at: RowAt) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _at| -> Result<CallOwned, ItemError> {
            let had = items_of(&model.state, at);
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

/// The names the project of `state` holds with their items, the oldest first.
fn names(state: &ProjectState) -> impl Iterator<Item = (EntryRef, RowNameOwned)> {
    state.items.iter().filter_map(|(id, item)| {
        let TypedItemOwned { ty, value } = &item.payload;
        row_name::read(&ty.krate.crate_id, &ty.path, value).map(|row| (*id, row))
    })
}

/// The items that name the row `at`, the oldest first.
fn items_of(state: &ProjectState, at: RowAt) -> Vec<EntryRef> {
    names(state).filter(|(_, row)| (row.track, row.channel) == at).map(|(id, _)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{at, clock, doer};
    use std::path::Path;
    use sw_api_types::ActorId;

    const ANNA: ActorId = ActorId(1);
    const AGENT: ActorId = ActorId(2);
    const SCK: RowAt = (TrackId(7), Index::new(1));
    const MOSI: RowAt = (TrackId(7), Index::new(2));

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

    fn name(text: &str) -> MaxLen<String, ROW_NAME_MAX> {
        MaxLen::new(text.to_owned()).expect("a short name")
    }

    fn named(tapes: &Tapes) -> Vec<(RowAt, String)> {
        row_names(tapes.captures()).into_iter().collect()
    }

    #[test]
    fn a_name_opens_again_with_the_project() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let path = folder.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        assert!(named(&tapes).is_empty(), "no row was named");
        tapes.name_row(by(AGENT), SCK, name("clock")).expect("named");
        tapes.name_row(by(AGENT), MOSI, name("data")).expect("named");
        assert!(tapes.unstored(), "a name is an unsaved change");
        drop(tapes);
        assert_eq!(named(&on(&path, 2)), [(SCK, "clock".to_owned()), (MOSI, "data".to_owned())]);
    }

    #[test]
    fn a_row_has_one_name_and_its_actor_undoes_it() {
        let mut tapes = tapes();
        tapes.name_row(by(ANNA), SCK, name("clock")).expect("named");
        tapes.name_row(by(ANNA), SCK, name("flash clock")).expect("another");
        assert_eq!(named(&tapes), [(SCK, "flash clock".to_owned())], "in place of the first");
        assert!(tapes.undo(by(AGENT)).is_err(), "the agent did nothing to undo");
        tapes.undo(by(ANNA)).expect("the second name");
        assert_eq!(named(&tapes), [(SCK, "clock".to_owned())]);
        tapes.unname_row(by(ANNA), SCK).expect("taken away");
        assert!(named(&tapes).is_empty());
        tapes.undo(by(ANNA)).expect("the taking away");
        assert_eq!(named(&tapes), [(SCK, "clock".to_owned())], "back");
    }

    #[test]
    fn a_row_without_a_name_has_none_to_take_away() {
        let mut tapes = tapes();
        tapes.name_row(by(ANNA), SCK, name("clock")).expect("named");
        let refused = tapes.unname_row(by(ANNA), MOSI);
        assert!(matches!(refused, Err(ItemError::Lookup(LookupError::UnknownEntry))), "refused: {refused:?}");
        assert_eq!(named(&tapes), [(SCK, "clock".to_owned())]);
    }
}
