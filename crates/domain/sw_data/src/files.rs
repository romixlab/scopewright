//! Files in a project: put in parts, read back as bytes or as lines, their media type by their first bytes (DATA-2).
//!
//! [FileWriter] takes one file in; [Puts] holds those that callers give part by part. [Reads] answers `data.read_file`.
//! A file is one value of the project's store, whose bytes lie in parts of 1 MiB, so none is ever whole in memory.
//!
//! Every call here may wait for a disk: none is made in a frame.

mod elsewhere;
mod moving;
mod put;
mod read;

pub use crate::media::media_type;
pub use elsewhere::Elsewhere;
pub use moving::{Moving, adds};
pub use put::{FileWriter, Giver, Leave, PUTS_MAX, PUTS_OF_ONE_MAX, PartSize, Puts, Room, Taken, Weighed};
#[cfg(not(target_arch = "wasm32"))]
pub use read::media_type_from;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use read::media_type_of;
pub use read::{FileKey, FileSource, Reads, StoredFile, TextFile};

use crate::names;
use eventfull_core::{BlobRef, PathContentOwned};
use eventfull_store::Store;
use std::sync::{Mutex, MutexGuard, PoisonError};
use sw_api_types::DataRoot;
use sw_data_api::{DataError, PathError, TableError};

/// The bytes of the file at `path` of `store`, by their hash and length.
///
/// # Errors
///
/// [PathError::Malformed], [PathError::WrongRoot] for a path not under `files/`, [PathError::NothingThere], and
/// [TableError::OtherKind] for what holds no bytes.
pub fn find(store: &Store, path: &str) -> Result<BlobRef, DataError> {
    check_root(path)?;
    let value = store.path_value(path).ok_or(DataError::Path { why: PathError::NothingThere })?;
    match value.content {
        PathContentOwned::Blob(file) => Ok(file.blob),
        _ => Err(DataError::Table { why: TableError::OtherKind }),
    }
}

/// What `of` guards, also after a panic: what it holds is changed in whole steps.
pub(crate) fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn check_root(path: &str) -> Result<(), DataError> {
    let why = match DataRoot::split(path) {
        Some((DataRoot::Files, _)) => return Ok(()),
        Some(_) => PathError::WrongRoot,
        None => PathError::Malformed,
    };
    Err(DataError::Path { why })
}

/// Refuses a path that something new may not have: each of its parts is a name that [names::check] takes. It answers its
/// root.
///
/// # Errors
///
/// [PathError::Malformed].
pub fn check_new(path: &str) -> Result<DataRoot, DataError> {
    let split = DataRoot::split(path).filter(|(_, rest)| rest.split('/').all(|part| names::check(part).is_ok()));
    split.map(|(root, _)| root).ok_or(DataError::Path { why: PathError::Malformed })
}
