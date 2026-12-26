//! The files a description names.

use std::fmt;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::string::FromUtf8Error;
use ve_chart_doc::limits::FILE_BYTES_MAX;
use ve_chart_doc::{FileError, Sources};

/// The files a description names, each at the path that its caller's function gives for the name, or refused by it.
#[derive(Debug, Clone, Copy)]
pub struct Files<F>(pub F);

impl<F: Fn(&str) -> Result<PathBuf, FileError>> Sources for Files<F> {
    fn text(&self, name: &str) -> Result<String, FileError> {
        let path = (self.0)(name)?;
        read_text(&path, FILE_BYTES_MAX).map_err(|error| FileError(error.to_string()))
    }
}

/// Why a file is no text for a chart.
#[derive(Debug)]
pub enum ReadError {
    /// The disk gives none.
    Disk(std::io::Error),
    /// It is a folder, a pipe or a device.
    NoFile,
    /// It is longer than it may be.
    TooLong {
        /// The most, in bytes.
        length_max: usize,
    },
    /// It is not UTF-8.
    NoText(FromUtf8Error),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disk(error) => write!(f, "the file cannot be read: {error}"),
            Self::NoFile => f.write_str("this is no file"),
            Self::TooLong { length_max } => write!(f, "the file is longer than {} MiB", length_max / (1024 * 1024)),
            Self::NoText(error) => write!(f, "the file is no UTF-8 text: {error}"),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Disk(error) => Some(error),
            Self::NoText(error) => Some(error),
            Self::NoFile | Self::TooLong { .. } => None,
        }
    }
}

/// The text of the file at `path`, at most `length_max` bytes.
///
/// # Errors
///
/// When it is no such text.
pub fn read_text(path: &Path, length_max: usize) -> Result<String, ReadError> {
    // asked before it is opened: opening a pipe waits for a writer
    if !path.metadata().map_err(ReadError::Disk)?.is_file() {
        return Err(ReadError::NoFile);
    }
    let file = File::open(path).map_err(ReadError::Disk)?;
    let most = u64::try_from(length_max).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes).map_err(ReadError::Disk)?;
    if bytes.len() > length_max {
        return Err(ReadError::TooLong { length_max });
    }
    String::from_utf8(bytes).map_err(ReadError::NoText)
}
