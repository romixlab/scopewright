//! Why a picture of a board cannot be read.

use std::fmt;

/// The file an error is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum File {
    /// The snapshot, `NAME.board.toml`.
    Board,
    /// The file with the names, `NAME.picture.toml`.
    Picture,
}

/// Why a picture of a board cannot be read, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct PcbError {
    /// The file it is in.
    pub file: File,
    /// The line of it, counted from 1; `None` where it is about the whole file.
    pub line: Option<u32>,
    /// What is wrong there.
    pub why: Why,
}

/// What is wrong with a file of a board.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Why {
    /// It is longer than such a file may be.
    TooLong {
        /// The most bytes it may have.
        bytes_max: usize,
    },
    /// It is no TOML, or not laid out as such a file.
    Toml(toml::de::Error),
    /// Another version of the layout than 1.
    Format {
        /// The version it says.
        met: u32,
    },
    /// More of something than a board may have.
    TooMany {
        /// What there is too much of.
        what: &'static str,
        /// The most there may be.
        most: usize,
    },
    /// A number that nothing on a board has: not finite, too far away, or a length of 0 or less.
    BadNumber {
        /// What it is of.
        what: &'static str,
    },
    /// A shape that encloses nothing.
    BadShape {
        /// What it is of.
        what: &'static str,
    },
    /// A name that stands there twice.
    Twice {
        /// The name.
        name: String,
    },
    /// The board has no such part.
    NoPart {
        /// The reference, or the pattern of references.
        part: String,
    },
    /// The part has no such pin.
    NoPin {
        /// The part.
        part: String,
        /// The number of the pin.
        number: String,
    },
    /// No pin is on such a net.
    NoNet {
        /// The name of the net.
        net: String,
    },
    /// The part is on the side of the board that is not shown.
    OtherSide {
        /// The part.
        part: String,
    },
    /// The board can be turned by 0, 90, 180 or 270 degrees only.
    BadTurn,
}

impl fmt::Display for PcbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.file {
            File::Board => "the board file",
            File::Picture => "the picture file",
        })?;
        if let Some(line) = self.line {
            write!(f, ", line {line}")?;
        }
        write!(f, ": {}", self.why)
    }
}

impl std::error::Error for PcbError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.why {
            Why::Toml(why) => Some(why),
            _ => None,
        }
    }
}

impl Why {
    /// The thing that is wrong in itself, and what is wrong with it; none where the file is wrong or something is missing.
    const fn flaw(&self) -> Option<(&str, &'static str)> {
        match self {
            Self::BadNumber { what } => Some((what, "has a number that no board has")),
            Self::BadShape { what } => Some((what, "encloses nothing")),
            Self::Twice { name } => Some((name.as_str(), "is there twice")),
            Self::OtherSide { part } => Some((part.as_str(), "is on the other side of the board")),
            Self::BadTurn => Some(("a board", "is turned by 0, 90, 180 or 270 degrees")),
            _ => None,
        }
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((thing, flaw)) = self.flaw() {
            return write!(f, "{thing} {flaw}");
        }
        match self {
            Self::TooLong { bytes_max } => write!(f, "it is longer than {bytes_max} bytes"),
            // the whole text of the error repeats the line of the file, which may be long
            Self::Toml(why) => f.write_str(why.message()),
            Self::Format { met } => write!(f, "it has format {met}, and this version reads format 1"),
            Self::TooMany { what, most } => write!(f, "it has more than {most} {what}"),
            Self::NoPart { part } => write!(f, "the board has no part {part}"),
            Self::NoPin { part, number } => write!(f, "{part} has no pin {number}"),
            Self::NoNet { net } => write!(f, "no pin is on the net {net}"),
            // written above, by [Self::flaw]
            Self::BadNumber { .. } | Self::BadShape { .. } | Self::Twice { .. } | Self::OtherSide { .. } | Self::BadTurn => Ok(()),
        }
    }
}
