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
    /// The first bytes of a longer file end before its first row does. A guess from more of them may do.
    SampleShort,
    /// The file is no text: too many of its characters are control characters or none in any encoding. A single byte
    /// that is no text is no error: the [Report](crate::Report) counts it.
    NotText {
        /// The line of the first of them.
        line: LineNumber,
        /// The encoding that fits best.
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
            Self::SampleShort => f.write_str("the first row is longer than the bytes looked at"),
            Self::NotText { line, encoding } => write!(f, "line {} is no {encoding} text, nor in another encoding", line.get()),
            Self::LineTooLong { line } => write!(f, "line {} is too long, or a quote in it is never closed", line.get()),
            Self::TooManyColumns { line } => write!(f, "line {} has too many columns", line.get()),
            Self::OpenQuote { line } => write!(f, "a quote in line {} is never closed", line.get()),
            Self::Choices(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for CsvError {}
