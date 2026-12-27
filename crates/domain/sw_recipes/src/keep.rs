//! The result of a recipe as new tables of the project.

use crate::data;
use crate::hand::unused;
use crate::lies::{Lies, made_with};
use crate::run::{Ran, count_of};
use core::ops::ControlFlow;
use eventfull_core::{InputReadOwned, TypedItemOwned};
use eventfull_dataset::{Conditions, HeldTable, RowCount, TableSource as _};
use eventfull_store::Store;
use std::sync::Arc;
use sw_api_types::DataPathOwned;
use sw_data::import::{SinkError, TableSink as _};
use sw_data::seen::{Lying, Mark};
use sw_data::tables::{Maker, Place, StoreSink, StoredAt, check_new, data_error, fill_table};
use sw_data_api::{DataError, PathError, RecipeKeptOwned, RecipesErrorOwned, TRY_TABLES_MAX};
use sw_items::recipe::{RECIPE_RESULT_PATH, RecipeResultOwned};
use sw_step_tries::said;
use ww_api::prelude::*;
use ww_si::Bytes;

/// Most names tried for a further table.
const NAMES_MAX: usize = 1_000;
/// The name of a further table that its step gave none a path takes.
const NAMELESS: &str = "more";

/// Where the result of a recipe goes.
pub struct NewResult {
    /// Its path.
    pub path: String,
    /// Take the place of what lies there.
    pub replace: bool,
    /// What lay there as it was let be replaced: anything else stays, and nothing is kept. `None` where nobody was asked.
    pub seen: Option<Lies>,
    /// Its note.
    pub note: String,
    /// Who makes it.
    pub maker: Maker,
}

impl Ran {
    /// Keeps the result in `store` as `new` says, all its tables in one step of undo. `room` tells how much more the disk may
    /// take; `go` is asked again and again, and [ControlFlow::Break] stops it with nothing listed.
    ///
    /// # Errors
    ///
    /// The path is in use or that of a table the recipe read, something else lies there than was seen, or the project does not
    /// take a table.
    pub fn keep(
        self,
        store: &Arc<Store>,
        mut new: NewResult,
        room: &(impl Fn() -> Option<Bytes<u64>> + Clone + Send + 'static),
        go: &mut dyn FnMut() -> ControlFlow<()>,
    ) -> Result<Vec<StoredAt>, RecipesErrorOwned> {
        check_new(store, &new.path, new.replace).map_err(data)?;
        if self.reads.iter().any(|read| *read.path == new.path) {
            // a recipe never changes what it read
            return Err(data(DataError::Path { why: PathError::Taken }));
        }
        new.maker.record.inputs = Vec::new();
        for read in &self.reads {
            if new.maker.record.inputs.iter().all(|input| input.run != read.run) {
                new.maker.record.inputs.push(InputReadOwned { run: read.run, tracks: Vec::new(), last_close: None });
            }
        }
        let result = RecipeResultOwned {
            recipe: self.recipe,
            at: self.at.and_then(|at| MaxLen::new(at).ok()),
            reads: self.reads,
            done: MaxLen::new(self.done).expect("a recipe has no more steps"),
        };
        let value = result.to_ww_bytes_owned().map_err(|_too_long| RecipesErrorOwned::TooLong)?;
        new.maker.record.application = Some(TypedItemOwned { ty: sw_items::type_ref_owned(RECIPE_RESULT_PATH), value });
        let goes = Goes {
            path: new.path.clone(),
            replace: new.replace,
            seen: new.seen.as_ref().and_then(|seen| seen.mark_of(&new.path)),
        };
        let mut tables = vec![(goes, new.note.clone(), self.table)];
        let mut used = vec![new.path.clone()];
        used.extend(result.reads.iter().map(|read| read.path.as_str().to_owned()));
        for (name, table) in self.beside {
            let goes = beside(store, &new, &name, &used)?;
            used.push(goes.path.clone());
            tables.push((goes, String::new(), table));
        }
        list(store, &new.maker, tables, room, go)
    }
}

/// The place of one table of a result.
struct Goes {
    path: String,
    replace: bool,
    /// What lies there, where the table takes the place of that alone.
    seen: Option<Mark>,
}

/// The place of the further table `name` beside the result `new`, none of `used`, and whether it takes the place of what lies
/// there: only where that came from the same run as the result whose place is taken.
fn beside(store: &Store, new: &NewResult, name: &str, used: &[String]) -> Result<Goes, RecipesErrorOwned> {
    let name = if sw_data::names::check(name).is_ok() { name } else { NAMELESS };
    let first = format!("{} {name}", new.path);
    let old = new.replace.then(|| made_with(store, &new.path)).flatten();
    let mut taken = used.to_vec();
    for _ in 0..NAMES_MAX {
        let path = unused(&first, &taken);
        if store.path_value(&path).is_none() {
            check_new(store, &path, false).map_err(data)?;
            return Ok(Goes { path, replace: false, seen: None });
        }
        // marked before it is looked at: what comes there after that is not replaced, nor one that nobody was shown
        let seen = match &new.seen {
            Some(seen) => seen.mark_of(&path),
            None => Some(Lying::at(store, &[&path]).mark),
        };
        if old.is_some() && seen.is_some() && !taken.contains(&path) && made_with(store, &path) == old {
            return Ok(Goes { path, replace: true, seen });
        }
        taken.push(path);
    }
    Err(data(DataError::Path { why: PathError::Taken }))
}

/// Writes `tables`, each with its place and its note, and lists them together.
fn list(
    store: &Arc<Store>,
    maker: &Maker,
    tables: Vec<(Goes, String, HeldTable)>,
    room: &(impl Fn() -> Option<Bytes<u64>> + Clone + Send + 'static),
    go: &mut dyn FnMut() -> ControlFlow<()>,
) -> Result<Vec<StoredAt>, RecipesErrorOwned> {
    let mut sinks = Vec::with_capacity(tables.len());
    for (Goes { path, replace, seen }, note, table) in tables {
        let conditions: Conditions = table.conditions().clone();
        let place = Place { path, conditions, note, replace };
        let room = room.clone();
        let mut sink = StoreSink::new(store, place, maker.clone()).held_to(seen).with_room(move || Ok(room()));
        let mut on = |_: RowCount| go();
        if !fill_table(&mut sink, &table, &mut on).map_err(not_kept)? {
            return Err(RecipesErrorOwned::Stopped);
        }
        sinks.push(sink);
    }
    // asked once more: from here on the result is there
    if go().is_break() {
        return Err(RecipesErrorOwned::Stopped);
    }
    StoreSink::list(&mut sinks).map_err(not_kept)?;
    Ok(sinks.into_iter().map(StoreSink::kept).collect())
}

fn not_kept(error: SinkError) -> RecipesErrorOwned {
    match error {
        SinkError::Refused(error) => data(data_error(&error)),
        SinkError::Full { .. } => RecipesErrorOwned::NotKept { why: said(&error.to_string()) },
        SinkError::Failed(ref why) => match why.downcast_ref::<DataError>() {
            Some(why) => data(why.clone()),
            None => RecipesErrorOwned::NotKept { why: said(&error.to_string()) },
        },
    }
}

/// The tables `kept` as an answer names them.
#[must_use]
pub fn stored(kept: &[StoredAt]) -> RecipeKeptOwned {
    let paths: Vec<_> = kept.iter().take(TRY_TABLES_MAX).filter_map(|kept| MaxLen::new(kept.path.clone()).ok()).collect();
    RecipeKeptOwned {
        paths_left_out: count_of(kept.len() - paths.len()),
        paths: MaxLen::new(paths.into_iter().map(DataPathOwned).collect()).expect("at most as many were taken"),
    }
}
