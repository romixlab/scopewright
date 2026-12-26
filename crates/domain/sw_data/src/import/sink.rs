//! Where the table of an import goes.

use super::message::size;
use core::fmt;
use eventfull_dataset::{Columns, DatasetError, Values};
use eventfull_reader_api::RestOwned;
use sw_import_csv::Report;
use ww_si::Bytes;

/// A table being written.
///
/// An import calls [begin](Self::begin) once, [append](Self::append) for each block of rows in order, [rest](Self::rest)
/// where a module of readers read the file, and [whole](Self::whole) at the end. Once all tables of the file are so far,
/// one call of [list](Self::list) lists them all, or none, and [kept](Self::kept) tells what each is known by.
///
/// A sink that is dropped without being listed belongs to an import that failed, was stopped or whose app ended: nothing of it
/// may ever be listed, and what it wrote is freed.
///
/// No call is made in a frame of the native app, so each may wait for a disk. On the web they run in a frame.
pub trait TableSink {
    /// What a table that is listed is known by.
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

    /// What only the rows of the file could show, with notes and what was left out: `rest` is of the whole file, and its places
    /// count in what was found, not in the parts taken.
    ///
    /// All rows are there, and nothing is listed yet.
    ///
    /// # Errors
    ///
    /// [SinkError] when the table cannot be completed; no table of the file is listed then.
    fn rest(&mut self, _rest: &RestOwned) -> Result<(), SinkError> {
        Ok(())
    }

    /// Everything of the table is there, with what `report` says of its text. It is completed, such as with a flush to the disk,
    /// but not listed: another table of the file may still fail.
    ///
    /// # Errors
    ///
    /// [SinkError] when it cannot be completed; no table of the file is listed then.
    fn whole(&mut self, report: &Report) -> Result<(), SinkError>;

    /// Lists `tables` in one commit: all of them, or none. They are those of one file, at least one, each of them
    /// [whole](Self::whole).
    ///
    /// # Errors
    ///
    /// [SinkError] when they cannot be listed; none of them is then.
    fn list(tables: &mut [Self]) -> Result<(), SinkError>
    where
        Self: Sized;

    /// What the table is known by, now that it is listed. Nothing can fail any more.
    fn kept(self) -> Self::Kept;
}

/// Hands rows to `sink`, once there is room for them.
///
/// # Errors
///
/// [SinkError::Full] where there is none; else what the sink says.
pub(crate) fn put(sink: &mut impl TableSink, values: Vec<Values>) -> Result<(), SinkError> {
    let needs = values
        .iter()
        .fold(Bytes::new(0), |all: Bytes<u64>, values| all.saturating_add(size_of_values(values)));
    if let Some(room) = sink.room()?.filter(|room| *room < needs) {
        return Err(SinkError::Full { needs, room });
    }
    sink.append(values)
}

/// What cells take in a table that is not packed: 8 bytes each, and the bytes of a text.
fn size_of_values(values: &Values) -> Bytes<u64> {
    let texts: usize = match values {
        Values::Texts(texts) => texts.iter().flatten().map(|text| text.len()).sum(),
        _ => 0,
    };
    size(values.len().saturating_mul(8).saturating_add(texts))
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
