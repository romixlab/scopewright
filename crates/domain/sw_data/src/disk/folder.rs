//! A folder that files are written to, opened once.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Error as IoError, ErrorKind};
use std::path::{Path, PathBuf};

/// An open folder. On Linux all is written through it as it was opened, wherever its path leads by then.
#[derive(Debug)]
pub(super) struct Folder {
    /// The path its files are written by.
    pub(super) at: PathBuf,
    /// Keeps [Self::at] open.
    _open: Option<File>,
}

impl Folder {
    /// Opens the folder at `path`, made if it is not there. One that `is_fixed` lies at that very path, with no link on the way.
    pub(super) fn open(path: &Path, is_fixed: bool) -> Result<Self, IoError> {
        if is_fixed {
            // looked at before a folder is made: none is made elsewhere
            let there = path.ancestors().find(|part| part.symlink_metadata().is_ok()).unwrap_or(path);
            check(&there.canonicalize()?, there)?;
        }
        std::fs::create_dir_all(path)?;
        let (open, at, real) = opened(path)?;
        if is_fixed {
            check(&real, path)?;
        }
        Ok(Self { at, _open: open })
    }

    /// The path by which the file for `place`, one of this folder, is written.
    pub(super) fn place(&self, place: &Path) -> PathBuf {
        self.at.join(place.file_name().unwrap_or(OsStr::new("")))
    }
}

/// Refuses a folder at `path` that lies at another place, `real`.
fn check(real: &Path, path: &Path) -> Result<(), IoError> {
    if real != path {
        return Err(IoError::new(ErrorKind::PermissionDenied, "the folder leads elsewhere now"));
    }
    Ok(())
}

/// The folder at `path` open, the path to write by, and where it lies.
#[cfg(target_os = "linux")]
fn opened(path: &Path) -> Result<(Option<File>, PathBuf, PathBuf), IoError> {
    use std::os::fd::AsRawFd as _;
    let open = File::open(path)?;
    let by = PathBuf::from(format!("/proc/self/fd/{}", open.as_raw_fd()));
    match std::fs::read_link(&by) {
        Ok(real) => Ok((Some(open), by, real)),
        // a system that shows no processes
        Err(_not_shown) => Ok((None, path.to_owned(), path.canonicalize()?)),
    }
}

/// The path to write by, and where it lies: no path names an open folder here.
#[cfg(not(target_os = "linux"))]
fn opened(path: &Path) -> Result<(Option<File>, PathBuf, PathBuf), IoError> {
    Ok((None, path.to_owned(), path.canonicalize()?))
}
