//! Tables and grids made and added to by one writer each (DATA-4).
//!
//! [Tables] answers `data.create`, `data.append` and `data.finish` of one project. [StoreSink] takes a whole table in, from an
//! import or a chain of steps. Both write through `eventfull_dataset`: a table is one run of the project with a track per
//! column, and its description lies at the path. [open] reads one.
//!
//! Every call here may wait for a disk: none is made in a frame.

mod error;
mod grid;
mod new;
mod sink;
mod writing;

pub(crate) use error::refused;
pub use error::{data_error, store_error};
pub use new::size;
pub use sink::{Place, StoreSink, StoredAt, fill_table, write_table};
pub use writing::{Gone, TABLES_MAX, TABLES_OF_ONE_MAX, Tables, WriterId};

use eventfull_core::{Actor, RunId, RunRecordOwned};
use eventfull_dataset::{Conditions, OpenDataset};
use eventfull_store::Store;
use sw_api_types::DataRoot;
use sw_data_api::{ConditionOwned, DataError, PathError};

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

/// Refuses a path where no table can lie.
fn check_path(path: &str) -> Result<(), DataError> {
    let why = match DataRoot::split(path) {
        Some((DataRoot::Data, _)) => return Ok(()),
        Some(_) => PathError::WrongRoot,
        None => PathError::Malformed,
    };
    Err(DataError::Path { why })
}
