//! Where the table of an import goes.

use core::fmt;
use eventfull_dataset::{Columns, DatasetError, Values};
use sw_import_csv::Report;
use ww_si::Bytes;

/// A table being written.
///
/// An import calls [begin](Self::begin) once, [append](Self::append) for each block of rows in order, and
/// [whole](Self::whole) at the end. It is dropped without `whole` when the import fails, is stopped or its app ends:
/// then nothing of it may ever be listed, and what it wrote is freed.
///
/// No call is made in a frame of the native app, so each may wait for a disk. On the web they run in a frame.
pub trait TableSink {
    /// What a table that is whole is known by.
    type Kept;

    /// Makes the table with these columns and no row.
    ///
    /// # Errors
    ///
    /// [SinkError] when there can be no such table here.
    fn begin(&mut self, columns: &Columns) -> Result<(), SinkError>;

    /// How much more the table may take, now; `None` where nothing limits it but [Self::append].
    ///
    /// It is asked before each block. The import ends with [SinkError::Full] at a block larger than this, so a small
    /// file whose rows are far shorter than its head does not fill a disk.
    ///
    /// # Errors
    ///
    /// [SinkError] when the place cannot be asked.
    fn room(&mut self) -> Result<Option<Bytes<u64>>, SinkError>;

    /// Adds rows at the end: a list of cells per column, of its kind and all of one length.
    ///
    /// # Errors
    ///
    /// [SinkError::Full] when the place is full, or another when it fails.
    fn append(&mut self, cells: Vec<Values>) -> Result<(), SinkError>;

    /// All rows are there: the table may be listed from now on, with what `report` says of its text.
    ///
    /// # Errors
    ///
    /// [SinkError] when it cannot be completed; nothing is listed then.
    fn whole(self, report: &Report) -> Result<Self::Kept, SinkError>;
}

/// Why a table was not written.
#[derive(Debug)]
pub enum SinkError {
    /// There is no room for the next rows.
    Full {
        /// What they take.
        needs: Bytes<u64>,
        /// What is left.
        room: Bytes<u64>,
    },
    /// The table is refused.
    Refused(DatasetError),
    /// The place it is written to failed.
    Failed(Box<dyn core::error::Error + Send + Sync>),
}

impl fmt::Display for SinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full { needs, room } => {
                let (needs, room) = (needs.get(), room.get());
                write!(f, "there is no room for the table: its next rows take {needs} bytes, and {room} are left")
            }
            Self::Refused(error) => write!(f, "the table is refused: {error}"),
            Self::Failed(error) => write!(f, "the table could not be written: {error}"),
        }
    }
}

impl core::error::Error for SinkError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Full { .. } => None,
            Self::Refused(error) => Some(error),
            Self::Failed(error) => Some(&**error),
        }
    }
}

impl From<DatasetError> for SinkError {
    fn from(error: DatasetError) -> Self {
        Self::Refused(error)
    }
}
