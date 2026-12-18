//! The recipes of derived tracks as a project stores them.
//!
//! A user item per result of an analysis (`sw_items::derived`), put when the session saves and read when a project
//! opens. A result is named by its producer
//! and the track it reads: the session keeps one result of each producer per track.

use crate::stored::{delete, put_payload};
use crate::tape_error::TapeError;
use std::collections::BTreeMap;
use sw_api_types::eventfull_core::{EntryRef, ProjectState, RunId, TrackId, TypeRefOwned, TypedItemOwned};
use sw_capture::Captures;
use sw_items::derived::{DERIVED_PATH, DerivedOwned};
use sw_items::{ITEMS_CRATE, ITEMS_VERSION, WIRE};
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

/// Most recipes a project's items give: one per result of every analysis, with room to spare.
pub const RECIPES_MAX: usize = 256;

/// What names a result among the project's recipes: its producer and the run and track it reads.
type Key = (String, RunId, TrackId);

/// Puts `recipes` as the project's recipe items in place of those it held.
///
/// An item whose recipe did not change stays. The items of results no longer listed are deleted, except those of a
/// producer not in `producers`, which the caller does not know.
///
/// # Errors
///
/// [TapeError::Encode] for a recipe that does not encode, [TapeError::Capture] or [TapeError::ItemIds] when the store
/// refuses an item; the recipes before it are put.
pub fn store(captures: &Captures, recipes: &[DerivedOwned], producers: &[&str]) -> Result<(), TapeError> {
    let mut held: BTreeMap<Key, (EntryRef, DerivedOwned)> = items(&captures.store().project().state())
        .into_iter()
        .map(|(id, recipe)| (key(&recipe), (id, recipe)))
        .collect();
    for recipe in recipes {
        let had = held.remove(&key(recipe));
        if had.as_ref().is_some_and(|(_, stored)| stored == recipe) {
            continue;
        }
        let value = recipe.to_ww_bytes_owned().map_err(TapeError::Encode)?;
        put_payload(captures, had.map(|(id, _)| id), TypedItemOwned { ty: type_ref(), value })?;
    }
    for (id, _) in held.into_values().filter(|(_, recipe)| producers.contains(&recipe.producer.as_str())) {
        delete(captures, id).map_err(TapeError::Capture)?;
    }
    Ok(())
}

/// The recipes the project of `captures` stores, at most [RECIPES_MAX]. An item that does not decode, as one of a
/// later revision, is left out.
pub fn load(captures: &Captures) -> Vec<DerivedOwned> {
    items(&captures.store().project().state())
        .into_iter()
        .map(|(_, recipe)| recipe)
        .take(RECIPES_MAX)
        .collect()
}

/// The recipes the project's items hold, by item id.
fn items(state: &ProjectState) -> Vec<(EntryRef, DerivedOwned)> {
    let recipes = state.items.iter().filter(|(_, item)| {
        let ty = &item.payload.ty;
        ty.krate.crate_id == ITEMS_CRATE && ty.path == DERIVED_PATH
    });
    recipes
        .filter_map(|(id, item)| Some((*id, DerivedOwned::from_ww_bytes_owned(&item.payload.value).ok()?)))
        .collect()
}

/// What names `recipe`'s result.
fn key(recipe: &DerivedOwned) -> Key {
    (recipe.producer.as_str().to_owned(), recipe.input_run, recipe.input_track)
}

/// The type of the item: `sw_items::Derived` on the crate's stable line.
fn type_ref() -> TypeRefOwned {
    TypeRefOwned {
        bundle: Vec::new(),
        krate: ITEMS_VERSION.make_owned(),
        path: DERIVED_PATH.into(),
        wire: Some(WIRE),
    }
}
