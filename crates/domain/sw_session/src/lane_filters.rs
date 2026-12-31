//! The filters of the lanes (TL-380): a user item of the project per track that has one. A filter is an entry of the actor who
//! wrote it, and undoes like one.

use crate::item::item;
use crate::items::{Editor, ItemError, edit_call, new_item};
use crate::tapes::Tapes;
use std::collections::BTreeMap;
use sw_api_types::eventfull_core::{CallOwned, DeleteItem, EntryRef, ItemEditOwned, ProjectState, TypedItemOwned};
use sw_api_types::{LookupError, TrackId};
use sw_items::track_filter::{self, TRACK_FILTER_MAX, TRACK_FILTER_PATH, TrackFilterOwned};
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};

impl Tapes {
    /// The text of the filter of each track that has one.
    pub fn lane_filters(&self) -> BTreeMap<TrackId, String> {
        // the newest of a track wins, where two copies of a project were brought together
        let store = self.captures().store();
        let state = store.project().state();
        filters(&state).map(|(_, filter)| (filter.track, filter.text.into_inner())).collect()
    }

    /// Filters the lane of `track` by `text`, in place of the filter it had.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn set_lane_filter(
        &mut self,
        by: Editor<'_>,
        track: TrackId,
        text: MaxLen<String, TRACK_FILTER_MAX>,
    ) -> Result<EntryRef, ItemError> {
        let value = TrackFilterOwned { track, text }.to_ww_bytes_owned().map_err(ItemError::Encode)?;
        let payload = TypedItemOwned { ty: sw_items::type_ref_owned(TRACK_FILTER_PATH), value };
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

    /// Takes the filter off the lane of `track`.
    ///
    /// # Errors
    ///
    /// [LookupError::UnknownEntry] when it has none, and whatever the store refuses the entry for.
    pub fn clear_lane_filter(&mut self, by: Editor<'_>, track: TrackId) -> Result<EntryRef, ItemError> {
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

/// The filters the project of `state` holds with their items, the oldest first.
fn filters(state: &ProjectState) -> impl Iterator<Item = (EntryRef, TrackFilterOwned)> {
    state.items.iter().filter_map(|(id, item)| {
        let TypedItemOwned { ty, value } = &item.payload;
        track_filter::read(&ty.krate.crate_id, &ty.path, value).map(|filter| (*id, filter))
    })
}

/// The items that hold a filter of `track`, the oldest first.
fn items_of(state: &ProjectState, track: TrackId) -> Vec<EntryRef> {
    filters(state).filter(|(_, filter)| filter.track == track).map(|(id, _)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{at, clock, doer};
    use std::path::Path;
    use sw_api_types::ActorId;
    use sw_capture::Captures;

    const ANNA: ActorId = ActorId(1);
    const BUS: TrackId = TrackId(7);
    const GPS: TrackId = TrackId(8);

    /// The session number `session` on the project file at `path`.
    fn on(path: &Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    fn by() -> Editor<'static> {
        Editor { actor: ANNA, doer: doer("someone"), now: at(100) }
    }

    fn text(text: &str) -> MaxLen<String, TRACK_FILTER_MAX> {
        MaxLen::new(text.to_owned()).expect("a short text")
    }

    fn kept(tapes: &Tapes) -> Vec<(TrackId, String)> {
        tapes.lane_filters().into_iter().collect()
    }

    #[test]
    fn a_filter_opens_again_with_the_project() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let path = folder.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        assert!(kept(&tapes).is_empty(), "a lane has none until one is set");
        tapes.set_lane_filter(by(), BUS, text("id == 0x123")).expect("set");
        tapes.set_lane_filter(by(), GPS, text("ok")).expect("set");
        drop(tapes);
        assert_eq!(kept(&on(&path, 2)), [(BUS, "id == 0x123".to_owned()), (GPS, "ok".to_owned())]);
    }

    #[test]
    fn a_lane_has_one_filter_and_each_change_is_undone() {
        let mut tapes = Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16]);
        tapes.set_lane_filter(by(), BUS, text("id == 1")).expect("set");
        tapes.set_lane_filter(by(), BUS, text("id == 2")).expect("another");
        assert_eq!(kept(&tapes), [(BUS, "id == 2".to_owned())], "in place of the first");
        tapes.undo(by()).expect("the second");
        assert_eq!(kept(&tapes), [(BUS, "id == 1".to_owned())]);
        tapes.clear_lane_filter(by(), BUS).expect("taken off");
        assert!(kept(&tapes).is_empty());
        tapes.undo(by()).expect("the taking off");
        assert_eq!(kept(&tapes), [(BUS, "id == 1".to_owned())], "back");
        let refused = tapes.clear_lane_filter(by(), GPS);
        assert!(matches!(refused, Err(ItemError::Lookup(LookupError::UnknownEntry))), "refused: {refused:?}");
    }
}
