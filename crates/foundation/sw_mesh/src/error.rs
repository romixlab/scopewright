//! Why a file does not read as a mesh.

use crate::Format;
use core::fmt;
use exact_units::units::{Byte, Line};
use exact_units::{Bytes, Index, IndexFrom1};

/// Where in a file something stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// In this line, 1 the first.
    Line(IndexFrom1<Line, u32>),
    /// At this byte, 0 the first.
    Byte(Index<Byte, u64>),
    /// Nowhere that can be named.
    File,
}

impl fmt::Display for Spot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Line(line) => write!(f, "line {}: ", line.get()),
            Self::Byte(byte) => write!(f, "byte {}: ", byte.get()),
            Self::File => Ok(()),
        }
    }
}

/// Why a file does not read as a mesh.
#[derive(Debug)]
#[non_exhaustive]
pub enum MeshError {
    /// The file ends inside of this.
    Cut(&'static str),
    /// Something else should stand here.
    Expected {
        /// Where.
        spot: Spot,
        /// What should stand there.
        what: &'static str,
    },
    /// Something is named that the file does not have.
    Missing {
        /// Where it is named.
        spot: Spot,
        /// What is missing.
        what: &'static str,
    },
    /// There are more of these than a file may have.
    TooMany {
        /// Of what.
        what: &'static str,
        /// How many are read.
        most: u32,
    },
    /// This is longer than what is read.
    TooLong {
        /// What.
        what: &'static str,
        /// How long it may be.
        most: Bytes<u64>,
    },
    /// A corner lies too far out or at no number.
    TooFar,
    /// The file needs this, which is not read.
    Unsupported(String),
    /// The file names this file, which lies outside of its folder.
    Outside(String),
    /// A file could not be read.
    File {
        /// Its name.
        name: String,
        /// Why not.
        source: std::io::Error,
    },
    /// The JSON of a glTF file does not read.
    Json(serde_json::Error),
    /// The XML of the file does not read.
    Xml(quick_xml::Error),
    /// The file reads as this, but no triangle with an area is in it.
    Empty(Format),
}

impl fmt::Display for MeshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cut(what) => write!(f, "the file ends inside of {what}"),
            Self::Expected { spot, what } => write!(f, "{spot}{what} should stand here"),
            Self::Missing { spot, what } => write!(f, "{spot}the file does not have {what}"),
            Self::TooMany { what, most } => write!(f, "the file has too many {what}; at most {most} are read"),
            Self::TooLong { what, most } => write!(f, "{what} is too long; at most {most} are read"),
            Self::TooFar => f.write_str("a corner lies too far out"),
            Self::Unsupported(what) => write!(f, "the file needs {what}, which is not read"),
            Self::Outside(name) => write!(f, "the file names {name}, which lies outside of its folder"),
            Self::File { .. } | Self::Json(_) | Self::Xml(_) | Self::Empty(_) => self.as_a_whole(f),
        }
    }
}

impl core::error::Error for MeshError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::File { source, .. } => Some(source),
            Self::Json(why) => Some(why),
            Self::Xml(why) => Some(why),
            _ => None,
        }
    }
}

impl MeshError {
    /// Says what is wrong with a file as a whole; nothing for the faults of one place in it.
    fn as_a_whole(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File { name, source } => write!(f, "{name} does not read: {source}"),
            Self::Json(why) => write!(f, "the JSON of the file is damaged: {why}"),
            Self::Xml(why) => write!(f, "the XML of the file is damaged: {why}"),
            Self::Empty(format) => write!(f, "the {format} file has no triangle with an area"),
            _ => Ok(()),
        }
    }

    /// That `what` should stand somewhere in the file.
    pub(crate) const fn expected(what: &'static str) -> Self {
        Self::Expected { spot: Spot::File, what }
    }

    /// That the file names `what` and does not have it.
    pub(crate) const fn missing(what: &'static str) -> Self {
        Self::Missing { spot: Spot::File, what }
    }
}

/// Most characters of a name out of a file that are kept.
const NAME_CHARS_MAX: usize = 120;
/// Most characters that are looked at for it: many parts may share a name of blanks without an end.
const NAME_LOOKS_MAX: usize = 1024;

/// A name out of a file as it is shown: without control characters, and cut to [`NAME_CHARS_MAX`].
pub(crate) fn shown(name: &str) -> String {
    let looked = name.chars().take(NAME_LOOKS_MAX).filter(|c| !c.is_control());
    let shown: String = looked.skip_while(|c| c.is_whitespace()).take(NAME_CHARS_MAX).collect();
    shown.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_shown_short_and_without_blanks_around_it() {
        assert_eq!(shown(" \n lid\u{7} of box \t"), "lid of box");
        assert_eq!(shown(&"a".repeat(500)).len(), NAME_CHARS_MAX);
        // nobody waits for the end of the blanks
        assert_eq!(shown(&format!("{}lid", " ".repeat(NAME_LOOKS_MAX))), "");
    }
}
