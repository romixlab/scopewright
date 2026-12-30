//! What of a file could not be read, and where.

use alloc::string::String;
use core::fmt;
use ww_si::IndexFrom1;
use ww_si::units::Line;

/// The number of a line, 1 the first.
pub type LineNumber = IndexFrom1<Line, u32>;

/// Most problems a [Database](crate::Database) keeps; the others are counted.
pub const PROBLEMS_MAX: usize = 200;

/// A statement that was left out, with its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The line of the mistake.
    pub line: LineNumber,
    /// What is wrong.
    pub fault: Fault,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line.get(), self.fault)
    }
}

impl core::error::Error for Problem {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        Some(&self.fault)
    }
}

/// What is wrong with a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Something else should stand here.
    Expected(&'static str),
    /// A text in quotes does not end.
    OpenText,
    /// The identifier is no CAN identifier.
    Identifier(u32),
    /// The signal is not in a message.
    NoMessage,
    /// The file has no message of this identifier.
    UnknownMessage(u32),
    /// The message has no signal of this name.
    UnknownSignal(String),
    /// Two messages have this identifier, or two signals of a message this name; the first is kept.
    Twice(String),
    /// The signal does not fit into its message.
    Layout(String),
    /// There are more of these than a file may have.
    TooMany(&'static str),
    /// The statement changes how signals are read, which is not supported yet.
    Unsupported(String),
    /// The file is longer than a file may be; its end is left out.
    TooLong,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expected(what) => write!(f, "{what} should stand here"),
            Self::OpenText => f.write_str("a text in quotes does not end"),
            Self::Identifier(id) => write!(f, "{id} is no CAN identifier"),
            Self::NoMessage => f.write_str("the signal stands in no message"),
            Self::UnknownMessage(id) => write!(f, "the file has no message {id}"),
            Self::UnknownSignal(name) => write!(f, "the message has no signal {name}"),
            Self::Twice(name) => write!(f, "{name} is there twice; the first is kept"),
            Self::Layout(name) => write!(f, "{name} does not fit into its message"),
            Self::TooMany(what) => write!(f, "too many {what}; this one is left out"),
            Self::Unsupported(keyword) => write!(f, "{keyword} is not supported yet"),
            Self::TooLong => f.write_str("the file is too long; its end is left out"),
        }
    }
}

impl core::error::Error for Fault {}
