//! The list of what is attached: a small file that only this person opens.

use crate::error::{disk, io, path};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::time::Duration;
use sw_api_types::DATA_PLACE_NAME_MAX;
use sw_data::names;
use sw_data_api::{DataError, DiskError, PLACES_MAX, PathError};
use sw_session_api::PROJECT_PATH_MAX;

/// Most places attached: beside them the project and this PC are listed.
pub const ATTACHED_MAX: usize = PLACES_MAX - 2;
/// The file with the list, in the library.
const FILE: &str = "attached.json";
/// The file whose lock gives the turn to change the list.
const LOCK: &str = ".attached.lock";
/// Longest list read: more than so many names and paths take.
const LIST_BYTES_MAX: u64 = 1 << 20;
/// Longest wait for another process that changes the list.
const TURN_WAIT_MAX: Duration = Duration::from_secs(2);
/// The ending of a project file.
const PROJECT: &str = "wwt";

/// A place attached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Attached {
    pub(crate) name: String,
    /// A folder or a project file.
    pub(crate) path: PathBuf,
}

/// What is attached, as `library` lists it.
pub(crate) fn list(library: &Path) -> Result<Vec<Attached>, DataError> {
    let file = match File::open(library.join(FILE)) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io(&error)),
    };
    let mut text = String::new();
    file.take(LIST_BYTES_MAX).read_to_string(&mut text).map_err(|_error| disk(DiskError::Io))?;
    let mut all: Vec<Attached> = serde_json::from_str(&text).map_err(|_error| DataError::Damaged)?;
    // a hand may have written it
    all.retain(|one| check_name(&one.name).is_ok() && one.path.is_absolute());
    all.truncate(ATTACHED_MAX);
    Ok(all)
}

/// Adds the folder or the project file at `at` to the list, called `name`.
///
/// # Errors
///
/// Nothing is added then: [PathError::Malformed] for a name no place may have, [PathError::Taken] for one in use,
/// [PathError::TooMany], [DiskError::NotFound] where `at` is no folder and no project file, and [DiskError::Refused] for a
/// folder with the library in it: what the app keeps for itself is no data.
pub(crate) fn add(library: &Path, name: &str, at: &Path) -> Result<(), DataError> {
    check_name(name)?;
    std::fs::create_dir_all(library).map_err(|error| io(&error))?;
    let at = place(library, at)?;
    change(library, |all| {
        if all.iter().any(|one| one.name == name) {
            return Err(path(PathError::Taken));
        }
        if all.len() >= ATTACHED_MAX {
            return Err(path(PathError::TooMany));
        }
        all.push(Attached { name: name.to_owned(), path: at });
        Ok(())
    })
}

/// The folder or the project file at `at` by its path without a link, where it may be attached beside `library`.
fn place(library: &Path, at: &Path) -> Result<PathBuf, DataError> {
    let at = at.canonicalize().map_err(|_error| disk(DiskError::NotFound))?;
    let is_project = at.is_file() && at.extension().is_some_and(|ending| ending.eq_ignore_ascii_case(PROJECT));
    if !at.is_dir() && !is_project {
        return Err(disk(DiskError::NotFound));
    }
    if library.canonicalize().is_ok_and(|library| library.starts_with(&at)) {
        return Err(disk(DiskError::Refused));
    }
    if at.to_str().is_none_or(|at| at.len() > PROJECT_PATH_MAX) {
        return Err(path(PathError::Malformed));
    }
    Ok(at)
}

/// Takes the place called `name` off the list.
///
/// # Errors
///
/// [PathError::NoPlace] where none has that name.
pub(crate) fn remove(library: &Path, name: &str) -> Result<(), DataError> {
    change(library, |all| {
        let before = all.len();
        all.retain(|one| one.name != name);
        if all.len() == before {
            Err(path(PathError::NoPlace))
        } else {
            Ok(())
        }
    })
}

/// Changes the list while no other process does.
fn change(library: &Path, change: impl FnOnce(&mut Vec<Attached>) -> Result<(), DataError>) -> Result<(), DataError> {
    let refused = |_error| disk(DiskError::Io);
    let _turn = sw_paths::take_turn(&library.join(LOCK), TURN_WAIT_MAX).map_err(refused)?;
    let mut all = list(library)?;
    change(&mut all)?;
    let text = serde_json::to_string_pretty(&all).map_err(|_error| DataError::Damaged)?;
    sw_paths::write_private(&library.join(FILE), &text).map_err(refused)
}

fn check_name(name: &str) -> Result<(), DataError> {
    let is_good = name.len() <= DATA_PLACE_NAME_MAX && names::check(name).is_ok();
    if is_good { Ok(()) } else { Err(path(PathError::Malformed)) }
}
