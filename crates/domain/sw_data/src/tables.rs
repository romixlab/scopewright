//! Tables and grids made and added to by one writer each (DATA-4).
//!
//! [Tables] answers `data.create`, `data.append` and `data.finish` of one project. [StoreSink] takes a whole table in, from an
//! import or a chain of steps. Both write through `eventfull_dataset`: a table is one run of the project with a track per
//! column, and its description lies at the path. [open] reads one.
//!
//! Every call here may wait for a disk: none is made in a frame.

mod error;
mod grid;
mod held;
mod new;
mod sink;
mod writing;

pub(crate) use error::refused;
pub use error::{data_error, store_error};
pub use grid::write_grid_held;
pub use held::GRID_BYTES_HELD_MAX;
pub use new::size;
pub use sink::{Place, StoreSink, StoredAt, fill_table, write_table};
pub use writing::{Gone, TABLES_MAX, TABLES_OF_ONE_MAX, Tables, WriterId};

use crate::names;
use eventfull_core::{Actor, RunId, RunRecordOwned};
use eventfull_dataset::{Conditions, OpenDataset};
use eventfull_store::Store;
use sw_api_types::{DataPathOwned, DataRoot};
use sw_data_api::{ConditionOwned, DataError, PathError};
use ww_api::prelude::MaxLen;

/// Who makes a table or a grid, and what it is made from.
#[derive(Debug, Clone, PartialEq)]
pub struct Maker {
    /// Whose entry it is, and whose undo.
    pub by: Actor,
    /// The program that makes it, its settings and what it reads: what `data.describe` tells of where a table came from.
    pub record: RunRecordOwned,
}

/// The table or the grid at `path` of `store`, open to read. No cell is read yet.
///
/// # Errors
///
/// [PathError::NothingThere], [PathError::WrongRoot], [PathError::Malformed], and [DataError::Damaged] for a description that
/// contradicts itself or its run.
pub fn open(store: &Store, path: &str) -> Result<OpenDataset, DataError> {
    check_path(path)?;
    if store.path_value(path).is_none() {
        return Err(DataError::Path { why: PathError::NothingThere });
    }
    eventfull_dataset::open(store, path).map_err(|error| data_error(&error))
}

/// Most numbers tried behind a name that is in use.
pub const NAMES_TRIED_MAX: u32 = 1_000;
/// Longest name [free_path] gives a table, before its number.
const FREE_NAME_BYTES_MAX: usize = 120;

/// The run with the cells of the entry at `path`; `None` where nothing lies there, or it has none.
#[must_use]
pub fn run_at(store: &Store, path: &str) -> Option<RunId> {
    store.path_value(path)?.runs.first().copied()
}

/// Refuses a project in memory that drops its oldest data: what a path names stays, with all that came after it, so one
/// table would take the room of a recording.
pub(crate) fn check_kept(store: &Store) -> Result<(), DataError> {
    if store.drops_oldest() {
        return Err(DataError::Path { why: PathError::Dropping });
    }
    Ok(())
}

/// The conditions `named` by a call, as a table keeps them.
///
/// # Errors
///
/// [TableError::Condition](sw_data_api::TableError::Condition) for a name that is empty or there twice, or a number that is
/// not finite.
pub fn conditions(named: &[ConditionOwned]) -> Result<Conditions, DataError> {
    new::conditions(named)
}

/// Refuses `path` for a new table or grid of `store`: no table can lie there, or it is in use and the new one does not
/// `replace` what is there.
///
/// # Errors
///
/// [PathError::WrongRoot], [PathError::Malformed], [PathError::Taken], and [PathError::Dropping] in a session that drops its
/// oldest.
pub fn check_new(store: &Store, path: &str, replace: bool) -> Result<(), DataError> {
    if crate::files::check_new(path)? != DataRoot::Data {
        return Err(DataError::Path { why: PathError::WrongRoot });
    }
    check_kept(store)?;
    if !replace && store.path_value(path).is_some() {
        return Err(DataError::Path { why: PathError::Taken });
    }
    Ok(())
}

/// A path under `data/` that nothing of `store` uses, for a new table called about `name`: what no path takes is left out of the
/// name, and a number follows one that is in use. `None` where all numbers up to [NAMES_TRIED_MAX] are in use.
#[must_use]
pub fn free_path(store: &Store, name: &str) -> Option<DataPathOwned> {
    let spaced = name.replace(['/', '\\', ':'], " ").replace(char::is_control, " ").replace(names::is_unseen, "");
    let words: Vec<&str> = spaced.split_whitespace().collect();
    let name = words.join(" ");
    let short = name.get(..name.floor_char_boundary(FREE_NAME_BYTES_MAX)).unwrap_or_default();
    let short = short.trim_end_matches(['.', ' ']);
    // a device of Windows, dots alone or nothing at all is no name
    let base = names::check(short).map_or("table", names::SafeName::as_str);
    (1..=NAMES_TRIED_MAX).find_map(|number| {
        let path = if number == 1 {
            format!("{}{base}", DataRoot::Data.prefix())
        } else {
            format!("{}{base} {number}", DataRoot::Data.prefix())
        };
        let is_free = store.path_value(&path).is_none();
        is_free.then(|| MaxLen::new(path).ok().map(DataPathOwned)).flatten()
    })
}

/// Refuses a path where no table can lie.
fn check_path(path: &str) -> Result<(), DataError> {
    let why = match DataRoot::split(path) {
        Some((DataRoot::Data, _)) => return Ok(()),
        Some(_) => PathError::WrongRoot,
        None => PathError::Malformed,
    };
    Err(DataError::Path { why })
}
