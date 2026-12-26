//! What the disk says, as a command answers it.

use eventfull_store::StoreError;
use std::io::{Error as IoError, ErrorKind};
use sw_data_api::{DataError, DiskError, PathError};

pub(crate) const fn path(why: PathError) -> DataError {
    DataError::Path { why }
}

pub(crate) const fn disk(why: DiskError) -> DataError {
    DataError::Disk { why }
}

/// `error` of a file that an entry lies in.
pub(crate) fn io(error: &IoError) -> DataError {
    match error.kind() {
        // a link or a folder is no entry
        ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidInput => path(PathError::NothingThere),
        ErrorKind::AlreadyExists => disk(DiskError::Exists),
        ErrorKind::PermissionDenied => disk(DiskError::Refused),
        _ => disk(DiskError::Io),
    }
}

/// `error` of a project file that is opened.
pub(crate) fn store(error: &StoreError) -> DataError {
    match error {
        StoreError::Io { error, .. } => io(error),
        _ => DataError::Damaged,
    }
}
