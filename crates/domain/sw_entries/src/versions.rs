//! The versions of an entry, the newest first.

use crate::facts::bytes_of;
use crate::index::described;
use crate::page::short;
use eventfull_core::{
    Actor, CallOwned, EditPathsOwned, PathContentOwned, PathEditOwned, PathValueOwned, ProjectModel, PutPathOwned, RemovePathOwned, RunId,
};
use eventfull_dataset::stored::DatasetOwned;
use eventfull_store::{CallMadeError, PathStep, Refused, Store, StoreError};
use std::collections::BTreeMap;
use sw_api_types::{DataPathOwned, DataRoot, EntryRef};
use sw_data_api::{DataError, DiskError, PathError, VERSIONS_PAGE_MAX, VersionInfoOwned, VersionPageOwned, VersionWhatOwned, WallTime};
use sw_items::project_script::{STORED_SCRIPT_PATH, StoredScriptOwned};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// Most versions looked through; older ones are not told.
const TRAIL_MAX: Count<Item, u32> = Count::new(65_536);
/// Most paths of scripts looked at for one of a number; far more than a project has scripts.
const SCRIPTS_READ_MAX: Count<Item, u32> = Count::new(1024);

/// The versions of the entry at `path` of `store`, the newest first and its moves followed back, from the one before `before`
/// on.
///
/// # Errors
///
/// [PathError::NothingThere] for a path that never had an entry, and [DataError::UnknownVersion] for a `before` that is none
/// of its versions.
pub fn versions(store: &Store, path: &str, before: Option<EntryRef>) -> Result<VersionPageOwned, DataError> {
    let steps = store.path_trail(path, TRAIL_MAX).steps;
    if steps.is_empty() {
        return Err(DataError::Path { why: PathError::NothingThere });
    }
    let told = told(&steps);
    let from = match before {
        None => 0,
        Some(before) => {
            let at = told.iter().position(|(step, _)| step.version.by.at == before);
            at.ok_or(DataError::UnknownVersion)?.saturating_add(1)
        }
    };
    let mut sizes = BTreeMap::new();
    let page: Vec<VersionInfoOwned> = told
        .iter()
        .skip(from)
        .take(VERSIONS_PAGE_MAX)
        .map(|(step, what)| VersionInfoOwned {
            version: step.version.by.at,
            what: what.clone(),
            by: step.version.by.actor,
            by_name: store.actor_name(step.version.by.actor).map(|name| short(&name)),
            at: WallTime::new(Nanos::new(step.version.by.wall.0)),
            size: step.version.value.as_ref().map_or(Bytes::new(0), |value| size(store, value, &mut sizes)),
        })
        .collect();
    let left_out = told.len().saturating_sub(from).saturating_sub(page.len());
    let next = page.last().filter(|_| left_out > 0).map(|last| last.version);
    Ok(VersionPageOwned {
        versions: MaxLen::new(page).expect("taken up to VERSIONS_PAGE_MAX"),
        left_out: Count::new(left_out as u64),
        next,
    })
}

/// Makes `version` of the entry at `path` of `store` the current one again, as an edit of `actor`. The current one stays as
/// it is, without an edit.
///
/// # Errors
///
/// [DataError::UnknownVersion] for a version the entry never had, or whose rows are gone, and for one of a script that lies at
/// another path now; what `check` says of the project as the edit is made, and what the store refuses.
pub fn go_back(
    store: &Store,
    actor: Actor,
    path: &str,
    version: EntryRef,
    check: impl FnOnce(&ProjectModel) -> Result<(), DataError>,
) -> Result<(), DataError> {
    let steps = store.path_trail(path, TRAIL_MAX).steps;
    let at = steps.iter().position(|step| step.version.by.at == version).ok_or(DataError::UnknownVersion)?;
    if at == 0 {
        return Ok(());
    }
    if steps[at]
        .version
        .value
        .as_ref()
        .and_then(script_number)
        .is_some_and(|script| has_script(store, script, path))
    {
        return Err(DataError::UnknownVersion);
    }
    // the value is put here, also where the version lay at another path before a move
    let at_path = path.to_owned();
    let edit = match &steps[at].version.value {
        Some(value) => PathEditOwned::Put(PutPathOwned { path: at_path, value: value.clone(), moved_from: None }),
        None => PathEditOwned::Remove(RemovePathOwned { path: at_path }),
    };
    let made = store.call_made_as(actor, |model, _| {
        check(model)?;
        Ok(CallOwned::EditPaths(EditPathsOwned { edits: vec![edit] }))
    });
    made.map(|_| ()).map_err(|error| match error {
        CallMadeError::Maker(error) => error,
        CallMadeError::Store(error) => refused(&error),
    })
}

/// Why the store makes no such edit.
fn refused(error: &StoreError) -> DataError {
    match error {
        StoreError::Refused(Refused::ReadOnly) => DataError::Path { why: PathError::ReadOnly },
        StoreError::Refused(_) => DataError::Path { why: PathError::TooMany },
        StoreError::Project(_) => DataError::UnknownVersion,
        _ => DataError::Disk { why: DiskError::Io },
    }
}

/// The number of the script that `value` holds.
fn script_number(value: &PathValueOwned) -> Option<u32> {
    let PathContentOwned::Typed(item) = &value.content else {
        return None;
    };
    let is_script = item.ty.krate.crate_id == sw_items::ITEMS_CRATE && item.ty.path == STORED_SCRIPT_PATH;
    let script = is_script.then(|| StoredScriptOwned::from_ww_bytes_owned(&item.value).ok())??;
    Some(script.id)
}

/// Whether the script of the number `script` lies at another path than `besides`: a project has no number twice.
fn has_script(store: &Store, script: u32, besides: &str) -> bool {
    let paths = store.paths_below(DataRoot::Scripts.prefix(), None, SCRIPTS_READ_MAX).paths;
    let mut others = paths.iter().filter(|path| *path != besides);
    others.any(|path| store.path_value(path).as_ref().and_then(script_number) == Some(script))
}

/// The steps told, each with what it did. One that only began a table which the next step made whole is the same version.
fn told(steps: &[PathStep]) -> Vec<(&PathStep, VersionWhatOwned)> {
    let mut told = Vec::with_capacity(steps.len());
    let mut newer: Option<Said> = None;
    for (at, step) in steps.iter().enumerate() {
        let said = step.version.value.as_ref().and_then(Said::of);
        let is_begun = said.as_ref().is_some_and(|said| said.is_growing);
        let is_same = matches!((&said, &newer), (Some(said), Some(newer)) if said.run == newer.run && !newer.is_growing);
        if !(is_begun && is_same) {
            let older = steps.get(at.saturating_add(1)).and_then(|older| older.version.value.as_ref()).and_then(Said::of);
            told.push((step, what(step, said.as_ref(), older.as_ref())));
        }
        newer = said;
    }
    told
}

/// What `step` did, from what is `said` since and what the `older` version said.
fn what(step: &PathStep, said: Option<&Said>, older: Option<&Said>) -> VersionWhatOwned {
    if step.version.value.is_none() {
        return VersionWhatOwned::Removed;
    }
    if let Some(from) = &step.version.moved_from {
        return VersionWhatOwned::Moved { from: DataPathOwned(short(from)) };
    }
    match (said, older) {
        (Some(said), Some(older)) if said.run == older.run && !older.is_growing => VersionWhatOwned::Described,
        _ => VersionWhatOwned::Put,
    }
}

/// What of a description tells one version from another.
struct Said {
    run: RunId,
    is_growing: bool,
}

impl Said {
    fn of(value: &PathValueOwned) -> Option<Self> {
        match described(value).ok()? {
            DatasetOwned::Table(table) => Some(Self { run: table.run, is_growing: table.rows.is_none() }),
            DatasetOwned::Grid(grid) => Some(Self { run: grid.run, is_growing: false }),
            DatasetOwned::Unknown(_) => None,
        }
    }
}

/// What `value` takes: the length of a file, or the cells of its run, each run asked once; 0 for one whose run does not read.
fn size(store: &Store, value: &PathValueOwned, sizes: &mut BTreeMap<RunId, Bytes<u64>>) -> Bytes<u64> {
    if let PathContentOwned::Typed(item) = &value.content
        && sw_recipes::is_recipe(value)
    {
        return Bytes::new(item.value.len() as u64);
    }
    if let PathContentOwned::Blob(kept) = &value.content {
        return Bytes::new(kept.blob.len);
    }
    let Ok(said) = described(value) else { return Bytes::new(0) };
    let Some(run) = value.runs.first().copied() else {
        return Bytes::new(0);
    };
    *sizes.entry(run).or_insert_with(|| bytes_of(store, run, &said).unwrap_or(Bytes::new(0)))
}
