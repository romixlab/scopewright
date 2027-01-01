//! User items of which a project keeps one for each thing they are about: a row, a track, an axis. Where two copies of a
//! project were brought together it may hold several; the newest counts, and the next change leaves one.

use crate::item::item;
use crate::items::{Editor, ItemError, edit_call, new_item};
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::{CallOwned, DeleteItem, EntryRef, ItemEditOwned, ProjectState, TypedItemOwned};
use sw_api_types::{LookupError, TrackId};

/// The items of `state` that `read` knows by their crate, type and bytes, with what it reads, the oldest first.
pub(crate) fn items_read<T>(state: &ProjectState, read: fn(&str, &str, &[u8]) -> Option<T>) -> impl Iterator<Item = (EntryRef, T)> {
    state.items.iter().filter_map(move |(id, item)| {
        let TypedItemOwned { ty, value } = &item.payload;
        read(&ty.krate.crate_id, &ty.path, value).map(|told| (*id, told))
    })
}

/// The entry `at` that puts `payload` in place of the items `had` for the same thing, the oldest first.
pub(crate) fn put(at: EntryRef, mut had: Vec<EntryRef>, payload: TypedItemOwned) -> Result<CallOwned, ItemError> {
    match had.pop() {
        None => new_item(at, Vec::new(), None, payload),
        Some(id) => {
            let put = ItemEditOwned::Put(item(id, payload));
            edit_call(core::iter::once(put).chain(had.into_iter().map(deleted)).collect())
        }
    }
}

/// The entry that takes the items `had` for one thing away.
///
/// # Errors
///
/// [LookupError::UnknownEntry] when there is none.
pub(crate) fn clear(had: Vec<EntryRef>) -> Result<CallOwned, ItemError> {
    if had.is_empty() {
        return Err(ItemError::Lookup(LookupError::UnknownEntry));
    }
    edit_call(had.into_iter().map(deleted).collect())
}

impl Tapes {
    /// Takes the items away that `had` finds for `track`, as [clear] does.
    pub(crate) fn clear_one(
        &mut self,
        by: Editor<'_>,
        track: TrackId,
        had: fn(&ProjectState, TrackId) -> Vec<EntryRef>,
    ) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _at| clear(had(&model.state, track)))
    }
}

/// The edit that deletes the item `id`.
pub(crate) fn deleted(id: EntryRef) -> ItemEditOwned {
    ItemEditOwned::Delete(DeleteItem { id })
}
