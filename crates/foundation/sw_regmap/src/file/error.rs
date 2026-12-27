//! Why a text is no map file, and where in it.

use super::{FILE_MAX, FORMAT, FORMAT_VERSION};
use crate::MapError;
use alloc::string::String;
use core::fmt;
use core::ops::Range;
use toml::Spanned;

/// Why a text is no map file, or a map cannot be written as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileError {
    /// The line it is on, counted from 1; `None` where it is about the whole file, or about a map to be written.
    pub line: Option<u32>,
    /// What is wrong there.
    pub why: Why,
}

/// What can be wrong with a map file. The texts are the beginning of what stands in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// It is longer than [FILE_MAX].
    TooLong,
    /// It is no TOML, or not of the form of a map file: a key is wrong, missing or of another kind.
    Toml(toml::de::Error),
    /// The map could not be written as TOML.
    Write(toml::ser::Error),
    /// It is another format, or a version this app does not read.
    Format {
        /// The format it names.
        format: String,
        /// The version it names.
        version: u32,
    },
    /// The map is outside its limits.
    Map(MapError),
    /// This is no address.
    Address(String),
    /// These are no bits.
    Bits(String),
    /// These are no bytes.
    Bytes(String),
    /// A width that nothing has.
    Width {
        /// The most bytes it may be.
        most: usize,
    },
    /// The mask has more or fewer bytes than the answer.
    Mask,
    /// A register has fields and says how its number reads.
    NumberAndFields,
    /// Another group has the name.
    GroupTwice,
}

impl Why {
    /// How a text that was read as none of its kind is to be written; empty for another reason.
    const fn form(&self) -> &'static str {
        match self {
            Self::Address(_) => "no address: write it in hex, as 0x1A",
            Self::Bits(_) => "no bits: write the highest and the lowest one, as 15:12, or one bit",
            Self::Bytes(_) => "no bytes: write each as two hex digits, as 3E 01",
            _ => "",
        }
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "a map file is at most {FILE_MAX} bytes"),
            // its own text repeats the line
            Self::Toml(why) => f.write_str(why.message()),
            Self::Write(why) => write!(f, "the map could not be written: {why}"),
            Self::Format { format, version } => {
                write!(f, "this is {format:?} version {version}; the app reads {FORMAT:?} version {FORMAT_VERSION}")
            }
            Self::Map(why) => why.fmt(f),
            Self::Address(text) | Self::Bits(text) | Self::Bytes(text) => write!(f, "{text:?} is {}", self.form()),
            Self::Width { most } => write!(f, "it is 1 to {most} bytes"),
            Self::Mask => f.write_str("the mask has as many bytes as the expected answer"),
            Self::NumberAndFields => f.write_str("a register with fields is no number: leave this out, or the fields"),
            Self::GroupTwice => f.write_str("another group has this name"),
        }
    }
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.why),
            None => self.why.fmt(f),
        }
    }
}

impl core::error::Error for FileError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match &self.why {
            Why::Toml(why) => Some(why),
            Why::Write(why) => Some(why),
            Why::Map(why) => Some(why),
            _ => None,
        }
    }
}

impl FileError {
    /// `why`, about the whole file.
    pub(super) const fn whole(why: Why) -> Self {
        Self { line: None, why }
    }

    /// What the reader of TOML says of `text`.
    pub(super) fn toml(text: &str, why: toml::de::Error) -> Self {
        Self {
            line: why.span().map(|span| line(text, &span)),
            why: Why::Toml(why),
        }
    }
}

/// What is wrong with a file, and where in its text.
#[derive(Debug)]
pub(super) struct Refused {
    /// The bytes of the text it is about.
    pub(super) at: Option<Range<usize>>,
    /// What is wrong there.
    pub(super) why: Why,
}

impl Refused {
    /// `why`, about what `told` holds.
    pub(super) fn new<T>(told: &Spanned<T>, why: Why) -> Self {
        Self { at: Some(told.span()), why }
    }

    /// The error with its line in `text`.
    pub(super) fn of(self, text: &str) -> FileError {
        FileError { line: self.at.map(|at| line(text, &at)), why: self.why }
    }
}

/// The line of `text` on which `at` begins, counted from 1.
fn line(text: &str, at: &Range<usize>) -> u32 {
    let ends = text.bytes().take(at.start).filter(|byte| *byte == b'\n').count();
    u32::try_from(ends).unwrap_or(u32::MAX).saturating_add(1)
}
