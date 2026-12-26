//! Files written to a folder of this PC.

use crate::files::find;
use crate::tables::store_error;
use core::fmt;
use core::ops::ControlFlow;
use eventfull_core::BlobRef;
use eventfull_store::{Store, StoreError};
use std::collections::BTreeSet;
use std::io::{Error as IoError, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_data_api::DataError;
use tempfile::TempPath;
use ww_si::{Bytes, Permille};

/// Why files are not taken out, or not all of them.
#[derive(Debug)]
pub enum NotOut {
    /// It was stopped; no file is there.
    Stopped,
    /// A file kept in the project does not read; no file is there.
    Read(StoreError),
    /// The drive refused a file before the first was at its place.
    Disk(IoError),
    /// This file was not put at its place, as one is there or the drive refused it. So many before it are at theirs.
    Place(PathBuf, IoError, usize),
}

impl NotOut {
    /// As a command answers it.
    #[must_use]
    pub fn data_error(&self) -> DataError {
        match self {
            Self::Read(error) => store_error(error),
            Self::Place(_, error, _) if error.kind() == std::io::ErrorKind::AlreadyExists => super::exists(),
            _ => DataError::Disk { why: sw_data_api::DiskError::Io },
        }
    }
}

impl fmt::Display for NotOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stopped => f.write_str("it was stopped"),
            Self::Read(error) => write!(f, "the file does not read from the project: {error}"),
            Self::Disk(error) => write!(f, "the drive refused the file: {error}"),
            Self::Place(file, error, before) => {
                let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy();
                write!(f, "{name:?} is not written: {error}")?;
                if *before > 0 {
                    write!(f, "; {before} before it are")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for NotOut {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Stopped => None,
            Self::Read(error) => Some(error),
            Self::Disk(error) | Self::Place(_, error, _) => Some(error),
        }
    }
}

/// Files of a project that are about to be written to a folder of this PC.
#[derive(Debug)]
pub struct Taking {
    store: Arc<Store>,
    files: Vec<(BlobRef, PathBuf)>,
    replace: bool,
}

impl Taking {
    /// The files at `entries` of `store`, each for its place among `places`.
    ///
    /// # Errors
    ///
    /// As [find], and [DiskError::Exists](sw_data_api::DiskError::Exists) for a place in use without `replace`. It is told here, before a job starts; the
    /// write itself never goes over a file that came since.
    pub fn new(store: &Arc<Store>, entries: &[&str], places: Vec<PathBuf>, replace: bool) -> Result<Self, DataError> {
        let blobs = entries.iter().map(|path| find(store, path)).collect::<Result<Vec<_>, _>>()?;
        if !replace && places.iter().any(|place| place.symlink_metadata().is_ok()) {
            return Err(super::exists());
        }
        Ok(Self {
            store: Arc::clone(store),
            files: blobs.into_iter().zip(places).collect(),
            replace,
        })
    }

    /// Writes them as [write_out] does; `tell` hears how much of all is written, and may stop it.
    ///
    /// # Errors
    ///
    /// [NotOut].
    pub fn write(&self, tell: &mut dyn FnMut(Permille<u16>) -> ControlFlow<()>) -> Result<(), NotOut> {
        let total: u64 = self.files.iter().map(|(blob, _)| blob.len).sum();
        let mut done = 0_u64;
        write_out(&self.store, &self.files, self.replace, &mut |part| {
            done = done.saturating_add(part.get());
            tell(share(done, total))
        })
    }
}

/// How much `done` is of `total`; all of it where there is nothing to do.
fn share(done: u64, total: u64) -> Permille<u16> {
    let share = (u128::from(done) * 1000).checked_div(u128::from(total)).unwrap_or(1000);
    Permille::new(u16::try_from(share).unwrap_or(1000).min(1000))
}

/// Writes the bytes of each of `files` of `store` to its place, over what is there with `replace`. Folders on the way are made.
///
/// All bytes are on the drive under other names before the first file goes to its place. `tell` hears how many bytes were
/// written since it was told last, and may stop the work until then.
///
/// # Errors
///
/// [NotOut]. Without `replace` a place in use, also by a link, leaves what is there.
pub fn write_out(
    store: &Store,
    files: &[(BlobRef, PathBuf)],
    replace: bool,
    tell: &mut dyn FnMut(Bytes<u64>) -> ControlFlow<()>,
) -> Result<(), NotOut> {
    let mut written = Vec::with_capacity(files.len());
    for (blob, place) in files {
        written.push((beside(store, blob, place, tell)?, place));
    }
    let mut names = BTreeSet::new();
    for (at, (file, place)) in written.into_iter().enumerate() {
        // two names that a drive may take for one: the later never goes over the earlier
        let is_first = names.insert(place.to_string_lossy().to_lowercase());
        put(file, place, replace && is_first).map_err(|error| NotOut::Place(place.clone(), error, at))?;
    }
    Ok(())
}

/// The bytes of `blob`, whole on the drive, in a file beside `place`; it is removed as the answer is dropped.
fn beside(store: &Store, blob: &BlobRef, place: &Path, tell: &mut dyn FnMut(Bytes<u64>) -> ControlFlow<()>) -> Result<TempPath, NotOut> {
    let folder = place.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder).map_err(NotOut::Disk)?;
    let mut file = made_in(folder).map_err(NotOut::Disk)?;
    let mut reader = store.blob_reader(blob).map_err(NotOut::Read)?;
    while let Some(part) = reader.next_part().map_err(NotOut::Read)? {
        if tell(Bytes::new(part.len() as u64)).is_break() {
            return Err(NotOut::Stopped);
        }
        file.write_all(part).map_err(NotOut::Disk)?;
    }
    file.as_file().sync_all().map_err(NotOut::Disk)?;
    Ok(file.into_temp_path())
}

/// A new file in `folder`, which others may read as any file made there.
fn made_in(folder: &Path) -> Result<tempfile::NamedTempFile, IoError> {
    let mut named = tempfile::Builder::new();
    named.prefix(".taken-out-").suffix(".part");
    #[cfg(unix)]
    named.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    named.tempfile_in(folder)
}

/// Moves `file` to `place`, over what is there with `replace`.
fn put(file: TempPath, place: &Path, replace: bool) -> Result<(), IoError> {
    let moved = if replace {
        file.persist(place)
    } else {
        file.persist_noclobber(place)
    };
    moved.map_err(|error| error.error)
}
