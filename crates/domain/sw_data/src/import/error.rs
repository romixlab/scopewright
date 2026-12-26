//! Why a text was not taken in.

use super::module_error::ModuleError;
use super::sink::SinkError;
use core::fmt;
use eventfull_dataset::DatasetError;
use std::io;
use sw_import_csv::CsvError;
use ww_si::{Bytes, Millis};

/// Why a text was not taken in. Nothing of it is listed then.
///
/// Its text is for a person. What it quotes comes from the file or from the process: show it as such.
#[derive(Debug)]
pub enum ImportError {
    /// The program that reads it did not start.
    Start(io::Error),
    /// That program ended before it was done, and why.
    Gone {
        /// Why, as the system says it.
        why: String,
    },
    /// That program gave no answer for so long.
    Hangs {
        /// How long it was waited for.
        after: Millis<u32>,
    },
    /// That program said what cannot be, so the app ended it.
    Nonsense(String),
    /// That program does not do this, for this reason: it is of another version.
    Refused(String),
    /// A module of readers did not read the file.
    Module(ModuleError),
    /// The text cannot be read as a table, or not with these choices.
    Csv(CsvError),
    /// No table has the columns chosen.
    Columns(DatasetError),
    /// The file could not be read.
    Source(io::Error),
    /// The file is not the one it was.
    Changed(FileChange),
    /// The table could not be written.
    Sink(SinkError),
    /// It was stopped.
    Cancelled,
}

/// How a file changed under an import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChange {
    /// It ended early while it was read.
    Short {
        /// How long it was when the import began.
        expected: Bytes<u64>,
        /// How much of it came.
        had: Bytes<u64>,
    },
    /// It went on past its end while it was read.
    Long {
        /// How long it was when the import began.
        expected: Bytes<u64>,
    },
    /// It is of another version than the one that was looked at.
    SinceLook,
}

impl fmt::Display for FileChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Short { expected, had } => {
                let (had, expected) = (had.get(), expected.get());
                write!(f, "the file changed while it was read: it ended after {had} of {expected} bytes")
            }
            Self::Long { expected } => {
                write!(f, "the file changed while it was read: it is longer than its {} bytes", expected.get())
            }
            Self::SinceLook => f.write_str("the file changed since it was looked at: look at it again before it is taken in"),
        }
    }
}

impl core::error::Error for FileChange {}

impl fmt::Display for ImportError {
    // spirit-level: allow(function-complexity) one sentence per variant, a split would scatter them
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start(error) => write!(f, "the program that reads the file did not start: {error}"),
            Self::Gone { why } => write!(f, "the program that reads the file is gone: {why}"),
            Self::Hangs { after } => {
                let after = core::time::Duration::from(*after);
                write!(f, "the program that reads the file gave no answer for {after:?}")
            }
            Self::Nonsense(why) => write!(f, "the program that reads the file spoke nonsense, so it was ended: {why}"),
            Self::Refused(why) => write!(f, "the program that reads the file refused: {why}"),
            Self::Module(error) => write!(f, "{error}"),
            Self::Csv(error) => write!(f, "{error}"),
            Self::Columns(error) => write!(f, "no table has these columns: {error}"),
            Self::Source(error) => write!(f, "the file could not be read: {error}"),
            Self::Changed(change) => write!(f, "{change}"),
            Self::Sink(error) => write!(f, "{error}"),
            Self::Cancelled => f.write_str("the import was stopped"),
        }
    }
}

impl core::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Start(error) | Self::Source(error) => Some(error),
            Self::Module(error) => Some(error),
            Self::Csv(error) => Some(error),
            Self::Columns(error) => Some(error),
            Self::Sink(error) => Some(error),
            Self::Changed(change) => Some(change),
            Self::Gone { .. } | Self::Hangs { .. } | Self::Nonsense(_) | Self::Refused(_) | Self::Cancelled => None,
        }
    }
}

impl From<CsvError> for ImportError {
    fn from(error: CsvError) -> Self {
        Self::Csv(error)
    }
}

impl From<SinkError> for ImportError {
    fn from(error: SinkError) -> Self {
        Self::Sink(error)
    }
}

/// The error of a process that said what cannot be.
pub(crate) fn nonsense(why: impl fmt::Display) -> ImportError {
    ImportError::Nonsense(why.to_string())
}
