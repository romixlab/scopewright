//! What is said of an entry changed, and entries removed, whatever they are (DATA-2, DATA-4).

use crate::files::check_new;
use crate::seen::{Lying, Mark, outermost};
use crate::tables::{conditions, data_error, refused, store_error};
use core::ops::Bound;
use eventfull_core::{
    Actor, CallOwned, EDIT_PATHS_MAX, EditPathsOwned, EntryRef, PathContentOwned, PathEditOwned, PathValueOwned, ProjectModel,
    PutPathOwned, RemovePathOwned, TypedItemOwned,
};
use eventfull_dataset::stored::{DatasetOwned, StoredGridOwned, StoredKindOwned, StoredLimitOwned, StoredTableOwned};
use eventfull_store::{CallMadeError, Store};
use std::collections::BTreeSet;
use sw_api_types::DataRoot;
use sw_data_api::{DataError, EntryChangeOwned, LimitOwned, PathError, TableError};
use sw_items::project_script::SCRIPT_NAME_MAX;

/// Changes the path, the note, the conditions and the limits of the entry at `path`, as `change` says, by one entry of `by`.
/// A folder has a path alone: all in it moves with it. It answers `None` where nothing is to change.
///
/// # Errors
///
/// Nothing is changed then: [PathError::NothingThere], [PathError::Taken] for a new path in use, [PathError::WrongRoot] for one
/// of another root, [PathError::Malformed] for one with a name no entry may have, or longer than a script's,
/// [PathError::TooMany] for a folder of more than one entry of the project holds; [TableError::OtherKind] for what the entry
/// cannot say, [TableError::Condition] and [TableError::Limit], [PathError::Changed] where something else lies there than `seen`
/// tells. A setting takes no change here: its path is its key.
pub fn set(store: &Store, by: Actor, (path, seen): (&str, Option<Mark>), change: &EntryChangeOwned) -> Result<Option<EntryRef>, DataError> {
    if root_of(path)? == DataRoot::Settings {
        return Err(refused(TableError::OtherKind));
    }
    let to = new_path(path, change)?;
    let says = says_more(change);
    if to == path && !says {
        let nothing = is_there(store, path).then_some(None);
        return nothing.ok_or(why(PathError::NothingThere));
    }
    made(store.call_made_as(by, |model, _| {
        Lying::check(model, &[path], seen)?;
        call(edits(model, changed(model, (path, to), change)?, (path, to))?)
    }))
}

/// The entries at and below `path` as `change` makes them on their way to `to`; the one at `path` alone where it stays.
fn changed(model: &ProjectModel, (path, to): (&str, &str), change: &EntryChangeOwned) -> Result<Vec<(String, PathValueOwned)>, DataError> {
    let mut moved = below(model, path);
    if moved.is_empty() {
        return Err(why(PathError::NothingThere));
    }
    if says_more(change) {
        say_at(&mut moved, path, change)?;
    }
    if to == path {
        moved.retain(|(at, _)| at == path);
    }
    Ok(moved)
}

/// Says what `change` does of the entry at `path` among `entries`.
fn say_at(entries: &mut [(String, PathValueOwned)], path: &str, change: &EntryChangeOwned) -> Result<(), DataError> {
    let entry = entries.iter_mut().find(|(at, _)| at == path);
    let (_, value) = entry.ok_or(why(PathError::NothingThere))?;
    say(value, change)
}

/// Whether an entry lies at `path`, or in a folder of that name.
fn is_there(store: &Store, path: &str) -> bool {
    store.path_value(path).is_some() || !store.paths_below(path, None, ONE).paths.is_empty()
}

/// Whether `change` says anything but a path.
fn says_more(change: &EntryChangeOwned) -> bool {
    change.note.is_some() || change.conditions.is_some() || change.limits.is_some()
}

/// Where `change` puts the entry at `path`: there, or at a new path of the same root.
fn new_path<'a>(path: &'a str, change: &'a EntryChangeOwned) -> Result<&'a str, DataError> {
    let root = root_of(path)?;
    let Some(to) = &change.path else {
        return Ok(path);
    };
    let to = to.0.as_str();
    if check_new(to)? != root {
        return Err(why(PathError::WrongRoot));
    }
    Ok(to)
}

/// Removes what lies at each of `paths`, and all in it for a folder, by one entry of `by`, which one undo takes back.
///
/// # Errors
///
/// Nothing is removed then: [PathError::NothingThere] for a path where nothing is, [PathError::TooMany] for more than one entry
/// of the project holds, [PathError::Changed] where something else lies there than `seen` tells. It answers `None` for no paths.
pub fn remove<'a>(
    store: &Store,
    by: Actor,
    paths: impl IntoIterator<Item = &'a str>,
    seen: Option<Mark>,
) -> Result<Option<EntryRef>, DataError> {
    let paths = paths.into_iter().collect::<Vec<_>>();
    for path in &paths {
        root_of(path)?;
    }
    if paths.is_empty() {
        return Ok(None);
    }
    made(store.call_made_as(by, |model, _| {
        Lying::check(model, &paths, seen)?;
        if paths.iter().any(|path| names_below(model, path).next().is_none()) {
            return Err(why(PathError::NothingThere));
        }
        let mut gone = Vec::new();
        for path in outermost(&paths) {
            let more = (EDIT_PATHS_MAX + 1).saturating_sub(gone.len());
            gone.extend(names_below(model, path).take(more).map(str::to_owned));
        }
        call(gone.into_iter().map(|path| PathEditOwned::Remove(RemovePathOwned { path })).collect())
    }))
}

/// The actors that put or changed what lies at `path` and in it, under every name it had; none where nothing is.
#[must_use]
pub fn makers(store: &Store, path: &str) -> BTreeSet<eventfull_core::ActorId> {
    let own = store.path_value(path).map(|_| path.to_owned());
    let below = store.paths_below(path, None, ENTRIES_MAX).paths;
    let paths: Vec<String> = own.into_iter().chain(below).collect();
    let steps = paths.iter().flat_map(|path| store.path_trail(path, STEPS_MAX).steps);
    steps.map(|step| step.version.by.actor).collect()
}

/// Most entries of a folder that are asked who made them: more than one edit takes.
const ENTRIES_MAX: ww_si::Count<ww_si::units::Item, u32> = ww_si::Count::new(EDIT_PATHS_MAX as u32 + 1);
/// Most versions of one entry that are asked who made them.
const STEPS_MAX: ww_si::Count<ww_si::units::Item, u32> = ww_si::Count::new(u32::MAX);

const ONE: ww_si::Count<ww_si::units::Item, u32> = ww_si::Count::new(1);

fn why(why: PathError) -> DataError {
    DataError::Path { why }
}

fn made(made: Result<EntryRef, CallMadeError<DataError>>) -> Result<Option<EntryRef>, DataError> {
    made.map(Some).map_err(|error| match error {
        CallMadeError::Maker(error) => error,
        CallMadeError::Store(error) => store_error(&error),
    })
}

fn call(edits: Vec<PathEditOwned>) -> Result<CallOwned, DataError> {
    if edits.len() > EDIT_PATHS_MAX {
        return Err(why(PathError::TooMany));
    }
    Ok(CallOwned::EditPaths(EditPathsOwned { edits }))
}

/// The root of `path`, an entry's or a folder's.
fn root_of(path: &str) -> Result<DataRoot, DataError> {
    DataRoot::split(path).map(|(root, _)| root).ok_or(why(PathError::Malformed))
}

/// The paths of the entry at `path` and of those in a folder of that name.
pub(crate) fn names_below<'m>(model: &'m ProjectModel, path: &str) -> impl Iterator<Item = &'m str> {
    let paths = &model.state.paths;
    let folder = format!("{path}/");
    let own = paths.get_key_value(path).map(|(at, _)| at.as_str());
    let after = paths
        .range::<str, _>((Bound::Excluded(folder.as_str()), Bound::Unbounded))
        .map(|(at, _)| at.as_str());
    own.into_iter().chain(after.take_while(move |at| at.starts_with(&folder)))
}

/// At most one more than an edit takes.
fn below(model: &ProjectModel, path: &str) -> Vec<(String, PathValueOwned)> {
    let named = names_below(model, path).take(EDIT_PATHS_MAX + 1);
    named.filter_map(|at| Some((at.to_owned(), model.state.paths.get(at)?.clone()))).collect()
}

/// The edits that put `values`, of the path `from` and those below it, at the path `to` and below that.
fn edits(model: &ProjectModel, values: Vec<(String, PathValueOwned)>, (from, to): (&str, &str)) -> Result<Vec<PathEditOwned>, DataError> {
    let (mut put, mut removed) = (Vec::new(), Vec::new());
    for (at, value) in values {
        let path = format!("{to}{}", at.strip_prefix(from).unwrap_or_default());
        let is_moved = path != at;
        if is_moved && model.state.paths.contains_key(&path) {
            return Err(why(PathError::Taken));
        }
        if DataRoot::split(&path).is_none_or(|(root, name)| root == DataRoot::Scripts && name.len() > SCRIPT_NAME_MAX) {
            // a folder with a longer name may make a path too long
            return Err(why(PathError::Malformed));
        }
        let moved_from = is_moved.then(|| at.clone());
        put.push(PathEditOwned::Put(PutPathOwned { path, value, moved_from }));
        if is_moved {
            removed.push(PathEditOwned::Remove(RemovePathOwned { path: at }));
        }
    }
    put.append(&mut removed);
    Ok(put)
}

/// Has the table or the grid of `value` say what `change` says of it.
fn say(value: &mut PathValueOwned, change: &EntryChangeOwned) -> Result<(), DataError> {
    let PathContentOwned::Typed(item) = &mut value.content else {
        // TODO(DATA-2): keep a note of a file.
        return Err(refused(TableError::OtherKind));
    };
    *item = said(item, change)?;
    Ok(())
}

fn said(item: &TypedItemOwned, change: &EntryChangeOwned) -> Result<TypedItemOwned, DataError> {
    let mut dataset = DatasetOwned::from_item(item).map_err(|error| data_error(&error))?;
    let conditions = change.conditions.as_ref().map(|new| conditions(new)).transpose()?;
    // as a new grid of them writes them
    let stored = |run| conditions.as_ref().map(|new| StoredGridOwned::new(run, &[], new).conditions);
    let note = change.note.as_ref().map(|note| note.to_string());
    match &mut dataset {
        DatasetOwned::Table(table) => {
            table.note = note.unwrap_or(core::mem::take(&mut table.note));
            table.conditions = stored(table.run).unwrap_or(core::mem::take(&mut table.conditions));
            if let Some(limits) = &change.limits {
                table.limits = stored_limits(table, limits)?;
            }
        }
        DatasetOwned::Grid(grid) if change.limits.is_none() => {
            grid.note = note.unwrap_or(core::mem::take(&mut grid.note));
            grid.conditions = stored(grid.run).unwrap_or(core::mem::take(&mut grid.conditions));
        }
        _ => return Err(refused(TableError::OtherKind)),
    }
    dataset.to_item().map_err(|error| data_error(&error))
}

/// `new` as `table` keeps them: each of a column of numbers of its own, its lower end below its upper one.
fn stored_limits(table: &StoredTableOwned, new: &[LimitOwned]) -> Result<Vec<StoredLimitOwned>, DataError> {
    let mut seen = BTreeSet::new();
    let mut limits = Vec::with_capacity(new.len());
    for new in new {
        let name = new.column.0.as_str();
        let column = table.columns.iter().find(|column| column.name == name).ok_or(refused(TableError::UnknownColumn))?;
        let is_finite = [new.lower, new.upper].into_iter().flatten().all(f64::is_finite);
        let is_range = new.lower.zip(new.upper).is_none_or(|(lower, upper)| lower <= upper);
        let is_number = matches!(column.kind, StoredKindOwned::Number);
        if !(is_finite && is_range && is_number && seen.insert(name)) {
            return Err(refused(TableError::Limit));
        }
        limits.push(StoredLimitOwned { column: name.to_owned(), lower: new.lower, upper: new.upper });
    }
    Ok(limits)
}
