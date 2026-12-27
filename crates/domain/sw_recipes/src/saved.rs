//! A recipe as the value at a path, and the record of a result.

use crate::data;
use eventfull_core::{
    Actor, CallOwned, EditPathsOwned, EntryRef, PathContentOwned, PathEditOwned, PathValueOwned, PutPathOwned, RunId, TypedItemOwned,
};
use eventfull_dataset::DatasetError;
use eventfull_store::{CallMadeError, Store, StoreError};
use sw_data::seen::{Lying, Mark};
use sw_data::tables::{check_new, data_error};
use sw_data_api::{DataError, PathError, RecipesErrorOwned};
use sw_items::ITEMS_CRATE;
use sw_items::recipe::{RECIPE_PATH, RECIPE_RESULT_PATH, RecipeOwned, RecipeResultOwned};
use sw_modules::InUse;
use ww_api::prelude::*;

/// Keeps `recipe` at `path` of `store`, as one step of undo of `by`. Without `replace` a path in use is refused, and so is one
/// where something else lies than was `seen`.
///
/// # Errors
///
/// No table could lie there either, [PathError::Changed] for what was not `seen`, a step that is on is not in use or has a
/// setting that does not count, or the project does not take it.
pub fn put(
    store: &Store,
    (path, replace, seen): (&str, bool, Option<Mark>),
    recipe: &RecipeOwned,
    modules: &InUse,
    by: Actor,
) -> Result<EntryRef, RecipesErrorOwned> {
    check_new(store, path, replace).map_err(data)?;
    crate::ready::check(modules, recipe)?;
    let value = recipe.to_ww_bytes_owned().map_err(|_too_long| RecipesErrorOwned::TooLong)?;
    let item = TypedItemOwned { ty: sw_items::type_ref_owned(RECIPE_PATH), value };
    let put = PutPathOwned {
        path: path.to_owned(),
        value: PathValueOwned {
            content: PathContentOwned::Typed(item),
            runs: Vec::new(),
            blobs: Vec::new(),
        },
        moved_from: None,
    };
    let made = store.call_made_as(by, |model, _| {
        if !replace && model.state.paths.contains_key(path) {
            return Err(DataError::Path { why: PathError::Taken });
        }
        Lying::check(model, &[path], seen)?;
        Ok(CallOwned::EditPaths(EditPathsOwned { edits: vec![PathEditOwned::Put(put)] }))
    });
    made.map_err(|error| match error {
        CallMadeError::Maker(error) => data(error),
        CallMadeError::Store(error) => data(store_error(error)),
    })
}

fn store_error(error: StoreError) -> DataError {
    data_error(&DatasetError::from(error))
}

/// The recipe at `path` of `store`; for a table that a recipe made, that one as it ran.
///
/// # Errors
///
/// Nothing lies there, it is no recipe, or it cannot be read.
pub fn get(store: &Store, path: &str) -> Result<RecipeOwned, RecipesErrorOwned> {
    let value = at(store, path)?;
    if let Some(recipe) = recipe_of(&value) {
        return recipe.and_then(fitting);
    }
    fitting(result_of(store, &value)?.recipe)
}

/// `recipe`, unless no answer has room for it: another program may have written it.
fn fitting(recipe: RecipeOwned) -> Result<RecipeOwned, RecipesErrorOwned> {
    if sw_step_tries::fits(&recipe) {
        Ok(recipe)
    } else {
        Err(RecipesErrorOwned::TooLong)
    }
}

/// What lies at `path`.
pub(crate) fn at(store: &Store, path: &str) -> Result<PathValueOwned, RecipesErrorOwned> {
    store.path_value(path).ok_or(data(DataError::Path { why: PathError::NothingThere }))
}

/// Whether `value` is a recipe, also one that does not read.
#[must_use]
pub fn is_recipe(value: &PathValueOwned) -> bool {
    matches!(&value.content, PathContentOwned::Typed(item) if is_of(item, RECIPE_PATH))
}

/// The recipe `value` is; `None` for anything else.
#[must_use]
pub fn recipe_of(value: &PathValueOwned) -> Option<Result<RecipeOwned, RecipesErrorOwned>> {
    let PathContentOwned::Typed(item) = &value.content else {
        return None;
    };
    is_of(item, RECIPE_PATH).then(|| RecipeOwned::from_ww_bytes_owned(&item.value).map_err(|_damaged| data(DataError::Damaged)))
}

/// How the table at `path` of `store` was made, all of it: what an export tells. `None` where no recipe made it, or nothing lies
/// there. [made](crate::made) is the part of it that an answer has room for.
///
/// # Errors
///
/// What the table keeps of its recipe cannot be read.
pub fn result(store: &Store, path: &str) -> Result<Option<RecipeResultOwned>, RecipesErrorOwned> {
    let Some(value) = store.path_value(path).filter(|value| !is_recipe(value)) else {
        return Ok(None);
    };
    match result_of(store, &value) {
        Ok(result) => Ok(Some(result)),
        Err(RecipesErrorOwned::NoRecipe) => Ok(None),
        Err(error) => Err(error),
    }
}

/// How the table `value` was made; an error where no recipe made it.
pub(crate) fn result_of(store: &Store, value: &PathValueOwned) -> Result<RecipeResultOwned, RecipesErrorOwned> {
    let run = run_of(value).ok_or(RecipesErrorOwned::NoRecipe)?;
    let record = store.run_record(run).map_err(|error| data(store_error(error)))?;
    let item = record
        .application
        .filter(|item| is_of(item, RECIPE_RESULT_PATH))
        .ok_or(RecipesErrorOwned::NoRecipe)?;
    RecipeResultOwned::from_ww_bytes_owned(&item.value).map_err(|_damaged| data(DataError::Damaged))
}

/// The run with the cells of `value`.
pub(crate) fn run_of(value: &PathValueOwned) -> Option<RunId> {
    value.runs.first().copied()
}

/// Whether `item` is of the type at `path` of the app's own item types.
fn is_of(item: &TypedItemOwned, path: &str) -> bool {
    item.ty.krate.crate_id == ITEMS_CRATE && item.ty.path == path
}
