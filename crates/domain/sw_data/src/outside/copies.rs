//! The copies of a project's files that other programs read.

use super::why_not;
use crate::disk::write_out;
use crate::files::{find, locked, media_type_of};
use crate::names;
use core::ops::ControlFlow;
use eventfull_store::Store;
use std::collections::VecDeque;
use std::io::Error as IoError;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use sw_data_api::{DataError, DiskError, PathError};
use tempfile::TempDir;
use ww_si::Bytes;

/// Most copies of one project at once; the oldest goes for one more.
pub const COPIES_MAX: usize = 32;

/// The copies made for the programs that read files of one project. They go as it is dropped or [cleared](Self::clear).
#[derive(Debug, Default)]
pub struct Copies(Mutex<VecDeque<TempDir>>);

impl Copies {
    /// A copy of the file at `path` of `store` for another program: under its own name, alone in a new folder of this user in
    /// `folder`, to read only.
    ///
    /// # Errors
    ///
    /// As [find]; [DiskError::NotOpened] for a file that [why_not] refuses; [PathError::Malformed] for a name no file may have; [DiskError::Io].
    pub fn make(&self, store: &Store, path: &str, folder: &Path) -> Result<PathBuf, DataError> {
        let blob = find(store, path)?;
        let name = path.rsplit('/').next().unwrap_or_default();
        let name = names::check(name).map_err(|_why| DataError::Path { why: PathError::Malformed })?;
        if why_not(name.as_str(), media_type_of(store, blob, path)?, Bytes::new(blob.len)).is_some() {
            return Err(DataError::Disk { why: DiskError::NotOpened });
        }
        let own = own_folder(folder).map_err(io)?;
        let file = own.path().join(name.as_str());
        write_out(store, &[(blob, file.clone())], false, &mut |_| ControlFlow::Continue(())).map_err(|error| error.data_error())?;
        read_only(&file).map_err(io)?;
        let oldest = {
            let mut kept = locked(&self.0);
            kept.push_back(own);
            if kept.len() > COPIES_MAX { kept.pop_front() } else { None }
        };
        drop(oldest);
        Ok(file)
    }

    /// Removes every copy. One that a program holds open where the system lets nobody remove it stays in the folder of
    /// temporary files.
    pub fn clear(&self) {
        let gone = core::mem::take(&mut *locked(&self.0));
        drop(gone);
    }
}

/// A new folder in `folder` that only this user may enter.
fn own_folder(folder: &Path) -> Result<TempDir, IoError> {
    let mut named = tempfile::Builder::new();
    named.prefix("scopewright-");
    #[cfg(unix)]
    named.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    named.tempdir_in(folder)
}

fn io(_error: IoError) -> DataError {
    DataError::Disk { why: DiskError::Io }
}

/// Takes from everyone the right to write or run `file`.
fn read_only(file: &Path) -> Result<(), IoError> {
    let mut rights = std::fs::metadata(file)?.permissions();
    #[cfg(unix)]
    std::os::unix::fs::PermissionsExt::set_mode(&mut rights, 0o400);
    #[cfg(not(unix))]
    rights.set_readonly(true);
    std::fs::set_permissions(file, rights)
}
