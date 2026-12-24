//! The user items the app itself keeps in a project: its tapes, recipes, colour, layout and comparison. Each is about
//! the whole project, found by its type.

use crate::tape_error::TapeError;
use sw_api_types::eventfull_core::{
    CallOwned, DeleteItem, EntryRef, NewItemOwned, ProjectState, PutItemsOwned, TypedItemOwned, UserItemOwned,
};
use sw_capture::{CaptureError, Captures};

/// Puts `payload` as an item about the whole project: item `had` when there is one, else a new one. Returns the
/// item's id.
pub(crate) fn put_payload(captures: &Captures, had: Option<EntryRef>, payload: TypedItemOwned) -> Result<EntryRef, TapeError> {
    let store = captures.store();
    if let Some(id) = had {
        store.call(CallOwned::PutItem(item(id, payload))).map_err(|e| TapeError::Capture(e.into()))?;
        return Ok(id);
    }
    let entry = store
        .call_made_as(captures.actor(), |_, at| {
            let id = at.item_id(0).ok_or(TapeError::ItemIds)?;
            Ok(CallOwned::PutItems(PutItemsOwned {
                items: vec![NewItemOwned { item: item(id, payload), credit: None }],
            }))
        })
        .map_err(|e| match e {
            sw_capture::eventfull_store::CallMadeError::Maker(e) => e,
            sw_capture::eventfull_store::CallMadeError::Store(e) => TapeError::Capture(e.into()),
        })?;
    entry.item_id(0).ok_or(TapeError::ItemIds)
}

/// Deletes the project's item `id` of a tape removed.
pub(crate) fn delete(captures: &Captures, id: EntryRef) -> Result<(), CaptureError> {
    captures.store().call(CallOwned::DeleteItem(DeleteItem { id }))?;
    Ok(())
}

/// A user item `id` about the whole project, holding `payload`.
pub(crate) fn item(id: EntryRef, payload: TypedItemOwned) -> UserItemOwned {
    UserItemOwned {
        id,
        anchors: Vec::new(),
        parent: None,
        payload,
        based_on: None,
        attachments: Vec::new(),
    }
}

/// The item of type `path` of crate `krate` in the project of `state`, and its bytes; `None` for a project with none.
pub(crate) fn item_of(state: &ProjectState, krate: &str, path: &str) -> Option<(EntryRef, Vec<u8>)> {
    state.items.iter().find_map(|(id, item)| {
        let ty = &item.payload.ty;
        (ty.krate.crate_id == krate && ty.path == path).then(|| (*id, item.payload.value.clone()))
    })
}
