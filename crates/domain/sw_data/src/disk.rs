//! Files between a folder of this PC and a project: the room that stays free, and files taken out (DATA-2).
//!
//! A file taken out is written beside its place under another name and moved there whole, so what is at its place is never
//! half a file. Whether the place is free and the move are one step of the system: of two that write there at once without
//! leave to replace, one wins, in any letter case the drive takes for the same name. A link at the place is not followed.

use crate::names;
use std::path::{Path, PathBuf};
use sw_data_api::{DataError, DiskError, PathError};
use ww_si::Bytes;

#[cfg(not(target_arch = "wasm32"))]
mod folder;
#[cfg(not(target_arch = "wasm32"))]
mod out;
#[cfg(not(target_arch = "wasm32"))]
pub use out::{NotOut, Taking, There, write_out};

/// Refuses `adds` bytes that would leave less than `keep` of the `free` ones on the drive. `free` is `None` where the system
/// does not tell; that refuses nothing.
///
/// # Errors
///
/// [DiskError::NoRoom].
pub fn room(free: Option<Bytes<u64>>, keep: Bytes<u64>, adds: Bytes<u64>) -> Result<(), DataError> {
    let is_kept = free.is_none_or(|free| free.get() >= keep.get().saturating_add(adds.get()));
    if is_kept {
        Ok(())
    } else {
        Err(DataError::Disk { why: DiskError::NoRoom { keep } })
    }
}

/// Where each of `entries` goes: the file `to`, or in it, `is_folder`, each under its own name.
///
/// # Errors
///
/// [PathError::Malformed] for an entry whose name no file may have, which may come from a stranger's project;
/// [DiskError::Exists] for two of one name, and for several into one file.
pub fn places(entries: &[&str], to: &Path, is_folder: bool) -> Result<Vec<PathBuf>, DataError> {
    if !is_folder {
        return match entries {
            [_] => Ok(vec![to.to_owned()]),
            _ => Err(exists()),
        };
    }
    let mut files = Vec::with_capacity(entries.len());
    let mut taken = std::collections::BTreeSet::new();
    for entry in entries {
        let name = entry.rsplit('/').next().unwrap_or_default();
        let name = names::check(name).map_err(|_why| DataError::Path { why: PathError::Malformed })?;
        if !taken.insert(name) {
            return Err(exists());
        }
        files.push(to.join(name.as_str()));
    }
    Ok(files)
}

fn exists() -> DataError {
    DataError::Disk { why: DiskError::Exists }
}
