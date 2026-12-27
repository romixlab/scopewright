//! The one file of an import, as its reader may ask for it (DATA-15).

use super::error::{FileChange, ImportError};
use super::message::size;
use super::opened::FileVersion;
use core::cell::Cell;
use eventfull_reader_api::{ASK_BYTES_MAX, FileInfoOwned};
use eventfull_table_host::{ByteSource, OwnError};
use std::io;
use ww_si::Bytes;

/// The file the person chose. No reader learns where it is, and none gets a byte of another.
///
/// The one who has it notes its size, and what tells its version, when it is opened. Each read gives an error once the file
/// is not that one any more.
pub trait FileBytes {
    /// Its name, without a folder.
    fn name(&self) -> &str;

    /// How many bytes it has.
    fn size(&self) -> Bytes<u64>;

    /// What tells its version beside its size, as noted when it was opened: the time of its last change, its number on the disk.
    /// The same file opened again has the same mark, and a changed one another. It is never shown.
    fn mark(&self) -> String;

    /// The `len` bytes at `at`. They lie within its [size](Self::size): that is checked before.
    ///
    /// # Errors
    ///
    /// They cannot be read, or the file changed.
    fn bytes(&mut self, at: Bytes<u64>, len: Bytes<u32>) -> io::Result<Vec<u8>>;

    /// Whether it is still what it was. It is asked once more after the last rows, before any table is listed.
    ///
    /// # Errors
    ///
    /// The file changed, or it cannot be told.
    fn unchanged(&mut self) -> io::Result<()>;
}

/// What a reader is told a file without a name is called: a pasted text. A reader takes no empty name.
const NAMELESS: &str = "Table";

/// What a reader is told of `file`.
#[must_use]
pub fn file_info(file: &dyn FileBytes) -> FileInfoOwned {
    let name = match file.name() {
        "" => NAMELESS,
        name => name,
    };
    FileInfoOwned { name: name.to_owned(), size: file.size().get() }
}

/// The version of `file`.
pub(crate) fn version(file: &dyn FileBytes) -> FileVersion {
    FileVersion { size: file.size(), mark: file.mark() }
}

/// The file as the readers' host takes it: each question is checked against the size here once more, right at the file.
/// An error is an [ImportError] in its box.
pub(crate) struct Asked<'a> {
    pub(crate) file: &'a mut dyn FileBytes,
    /// The bytes given so far.
    pub(crate) given: &'a Cell<Bytes<u64>>,
}

impl ByteSource for Asked<'_> {
    fn bytes(&mut self, at: u64, len: u32) -> Result<Vec<u8>, OwnError> {
        let whole = self.file.size();
        let end = at.checked_add(u64::from(len)).filter(|end| *end <= whole.get());
        if end.is_none() || len > ASK_BYTES_MAX {
            return Err("the bytes asked for are not in the file".into());
        }
        let bytes = self.file.bytes(Bytes::new(at), Bytes::new(len)).map_err(ImportError::Source)?;
        let came = size(bytes.len());
        if came.get() != u64::from(len) {
            let had = Bytes::new(at).saturating_add(came);
            return Err(ImportError::Changed(FileChange::Short { expected: whole, had }).into());
        }
        self.given.set(self.given.get().saturating_add(came));
        Ok(bytes)
    }
}
