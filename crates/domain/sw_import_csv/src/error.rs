//! Why a text can't be read as a table.

use std::fmt;

use crate::{Encoding, LineNumber};

/// Why a text can't be read as a table. A single cell that does not fit its column is no error: it is counted in the
/// [Report](crate::Report).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CsvError {
    /// There is no line with a value.
    Empty,
    /// This encoding is not read.
    Encoding(Encoding),
    /// The bytes of a line are no text in the encoding chosen.
    NotText {
        /// The line.
        line: LineNumber,
        /// The encoding chosen.
        encoding: Encoding,
    },
    /// A line, with the lines a quoted cell spans, is longer than [LINE_BYTES_MAX](crate::LINE_BYTES_MAX): mostly a
    /// quote that nothing closes.
    LineTooLong {
        /// The line it begins at.
        line: LineNumber,
    },
    /// A line has more cells than [COLUMNS_MAX](crate::COLUMNS_MAX).
    TooManyColumns {
        /// The line.
        line: LineNumber,
    },
    /// The file ends inside a quoted cell, so its last rows are not known.
    OpenQuote {
        /// The line the cell's row begins at.
        line: LineNumber,
    },
    /// The choices contradict each other, and how: `two columns are named "gain"`.
    Choices(String),
}

impl fmt::Display for CsvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the file has no values"),
            Self::Encoding(encoding) => write!(f, "{encoding} text is not read"),
            Self::NotText { line, encoding } => write!(f, "line {} is no {encoding} text", line.get()),
            Self::LineTooLong { line } => write!(f, "line {} is too long, or a quote in it is never closed", line.get()),
            Self::TooManyColumns { line } => write!(f, "line {} has too many columns", line.get()),
            Self::OpenQuote { line } => write!(f, "a quote in line {} is never closed", line.get()),
            Self::Choices(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for CsvError {}
