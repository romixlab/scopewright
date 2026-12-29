//! How a table came to be that a recipe made, and whether it would come out the same now.

use crate::data;
use crate::found::{STEP_BYTES_MAX, cut, put_pairs};
use crate::run::rows_of;
use crate::saved::{at, recipe_of, result_of, run_of};
use eventfull_dataset::{OpenDataset, TableSource as _};
use eventfull_store::Store;
use serde_json::Value;
use std::collections::BTreeSet;
use sw_api_types::DataPathOwned;
use sw_data_api::{DataError, RECIPE_READS_SHOWN_MAX, RecipeMadeOwned, RecipeReadShownOwned, RecipesErrorOwned};
use sw_items::recipe::{RecipeOwned, RecipeReadOwned, RecipeResultOwned, RecipeStepDoneOwned, RecipeStepOwned};
use sw_step_tries::{AnswerRoom, ITEMS_BYTES_MAX, said};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Item;

/// Most tables looked at for whether one is stale: those it was made from, and what those were.
const LOOKS_MAX: usize = 64;

/// How the table at `path` of `store` was made, its steps from `from` on.
///
/// # Errors
///
/// Nothing lies there, or no recipe made it.
pub fn made(store: &Store, path: &str, from: Option<Index<Item, u32>>) -> Result<RecipeMadeOwned, RecipesErrorOwned> {
    let value = at(store, path)?;
    if recipe_of(&value).is_some() {
        return Err(RecipesErrorOwned::NoRecipe);
    }
    let result = result_of(store, &value)?;
    let mut room = AnswerRoom::new(ITEMS_BYTES_MAX);
    let mut own = room.part(5);
    let first = result.reads.iter().take(RECIPE_READS_SHOWN_MAX).map(read).collect::<Result<Vec<_>, _>>()?;
    let (reads, _) = own.first(first.into_iter());
    own.give_back(&mut room);
    let from = from.map_or(0, |from| usize::try_from(from.get()).unwrap_or(usize::MAX)).min(result.done.len());
    let stale = why_stale(store, path, &result).map(|why| said(&why));
    let count = result.done.len();
    let steps = result.done.into_inner().into_iter().skip(from);
    let (done, left_out) = room.first(steps.map(answered));
    let next = (left_out.get() > 0).then(|| Index::new(u32::try_from(count).unwrap_or(u32::MAX) - left_out.get()));
    let recipe = result.at.map(path_of).transpose()?;
    Ok(RecipeMadeOwned { recipe, reads, stale, done, next })
}

/// `step` as an answer holds two of them.
fn answered(mut step: RecipeStepDoneOwned) -> RecipeStepDoneOwned {
    let mut room = AnswerRoom::new(STEP_BYTES_MAX);
    let pairs = core::mem::take(&mut step.band_pairs).into_inner();
    let mut step = cut(step, &mut room);
    put_pairs(&mut step, pairs, &mut room);
    step
}

fn path_of<const A: usize>(path: MaxLen<String, A>) -> Result<DataPathOwned, RecipesErrorOwned> {
    MaxLen::new(path.into_inner()).map(DataPathOwned).map_err(|_too_long| data(DataError::Damaged))
}

fn read(read: &RecipeReadOwned) -> Result<RecipeReadShownOwned, RecipesErrorOwned> {
    Ok(RecipeReadShownOwned {
        path: path_of(read.path.clone())?,
        run: read.run,
        rows: read.rows,
    })
}

/// Why the table at `path` of `store` may not be what its recipe would make now, in a sentence of the app; `None` where
/// nothing changed, or no recipe made it. It is still what it was.
#[must_use]
pub fn stale(store: &Store, path: &str) -> Option<String> {
    let value = store.path_value(path).filter(|value| recipe_of(value).is_none())?;
    why_stale(store, path, &result_of(store, &value).ok()?)
}

/// [stale] of the table at `path` that `result` tells of, and of those it was made from.
fn why_stale(store: &Store, path: &str, result: &RecipeResultOwned) -> Option<String> {
    if let Some(why) = changed(store, result) {
        return Some(why);
    }
    let mut seen = BTreeSet::from([path.to_owned()]);
    let mut left: Vec<String> = result.reads.iter().map(|read| read.path.as_str().to_owned()).collect();
    while let Some(path) = left.pop() {
        if seen.len() >= LOOKS_MAX || !seen.insert(path.clone()) {
            continue;
        }
        let of = store.path_value(&path).filter(|value| recipe_of(value).is_none());
        let Some(of) = of.and_then(|value| result_of(store, &value).ok()) else {
            continue;
        };
        if let Some(why) = changed(store, &of) {
            return Some(format!("{path}, which it was made from, is stale: {why}"));
        }
        left.extend(of.reads.iter().map(|read| read.path.as_str().to_owned()));
    }
    None
}

/// What of the tables and the recipe that `result` names is another thing now.
fn changed(store: &Store, result: &RecipeResultOwned) -> Option<String> {
    let table = result.reads.iter().find_map(|read| {
        let path = read.path.as_str();
        let Some(value) = store.path_value(path) else {
            return Some(format!("nothing lies at {path} any more"));
        };
        if run_of(&value) != Some(read.run) {
            return Some(format!("another table lies at {path} now"));
        }
        let OpenDataset::Table(table) = eventfull_dataset::open_version(store, &value).ok()? else {
            return None;
        };
        (rows_of(table.row_count()) > read.rows).then(|| format!("{path} has more rows now"))
    });
    table.or_else(|| {
        let path = result.at.as_ref()?.as_str();
        let Some(now) = store.path_value(path).as_ref().and_then(recipe_of) else {
            return Some(format!("the recipe {path} is gone"));
        };
        let is_other = now.is_ok_and(|now| !does_the_same(&now, &result.recipe));
        is_other.then(|| format!("the recipe {path} was changed"))
    })
}

/// Whether the steps of both that are on are the same, with the same settings and columns.
fn does_the_same(a: &RecipeOwned, b: &RecipeOwned) -> bool {
    let on = |recipe: &RecipeOwned| recipe.steps.iter().filter(|step| step.is_on).cloned().collect::<Vec<_>>();
    let (a, b) = (on(a), on(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| is_same(a, b))
}

fn is_same(a: &RecipeStepOwned, b: &RecipeStepOwned) -> bool {
    let settings = |step: &RecipeStepOwned| serde_json::from_str::<Value>(&step.settings).ok();
    let has_same_settings = a.settings == b.settings || settings(a).is_some_and(|a| settings(b) == Some(a));
    a.module == b.module && a.step == b.step && a.inputs == b.inputs && has_same_settings
}
