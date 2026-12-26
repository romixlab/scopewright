//! A file of this PC, read in parts as one of a project is (DATA-8).

use crate::files::{FileKey, FileSource};
use std::fs::File;
use std::io::{Error as IoError, ErrorKind, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use sw_data_api::{DataError, DiskError, WallTime};
use ww_si::{Bytes, Nanos};

/// Most bytes read at once.
const PART_MAX: u64 = 1 << 20;

/// A file of this PC, open to read. It is as long as it was when it was opened.
#[derive(Debug)]
pub struct PlainFile {
    path: PathBuf,
    file: File,
    size: Bytes<u64>,
    changed: WallTime,
}

impl PlainFile {
    /// Opens the file at `path`.
    ///
    /// # Errors
    ///
    /// The system's, and [ErrorKind::InvalidInput] for what is no plain file: a folder, a link, a device.
    pub fn open(path: &Path) -> Result<Self, IoError> {
        // looked at first: to open a pipe waits for its other end
        if !path.symlink_metadata()?.is_file() {
            return Err(IoError::new(ErrorKind::InvalidInput, "it is no plain file"));
        }
        let file = File::open(path)?;
        let said = file.metadata()?;
        Ok(Self {
            path: path.to_owned(),
            file,
            size: Bytes::new(said.len()),
            changed: said.modified().map_or(WallTime::new(Nanos::new(0)), wall_time),
        })
    }

    /// Where it lies.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether it still has the length and the time it was opened with.
    #[must_use]
    pub fn is_unchanged(&self) -> bool {
        let same = |said: std::fs::Metadata| said.len() == self.size.get() && said.modified().is_ok_and(|at| wall_time(at) == self.changed);
        self.file.metadata().is_ok_and(same)
    }

    /// When it changed last.
    #[must_use]
    pub const fn changed(&self) -> WallTime {
        self.changed
    }
}

/// `time` as the calendar tells it, 0 where it is not within 290 years of 1970.
#[must_use]
pub fn wall_time(time: SystemTime) -> WallTime {
    let since = time.duration_since(UNIX_EPOCH).ok().and_then(|since| i64::try_from(since.as_nanos()).ok());
    WallTime::new(Nanos::new(since.unwrap_or(0)))
}

impl FileSource for PlainFile {
    fn key(&self) -> FileKey {
        FileKey::OnDisk { path: self.path.clone(), size: self.size, changed: self.changed }
    }

    fn size(&self) -> Bytes<u64> {
        self.size
    }

    fn read_at(&self, at: Bytes<u64>) -> Result<Vec<u8>, DataError> {
        let left = self.size.get().saturating_sub(at.get()).min(PART_MAX);
        let mut bytes = Vec::new();
        let mut file = &self.file;
        let read = file.seek(SeekFrom::Start(at.get())).and_then(|_| file.take(left).read_to_end(&mut bytes));
        read.map_err(|_error| DataError::Disk { why: DiskError::Io })?;
        Ok(bytes)
    }
}
