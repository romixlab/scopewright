//! What of a file could not be read, and where.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use ww_si::units::{Item, Line};
use ww_si::{Count, IndexFrom1};

/// The number of a line, 1 the first.
pub type LineNumber = IndexFrom1<Line, u32>;

/// Most problems a [Database](crate::Database) keeps; the others are counted.
pub const PROBLEMS_MAX: usize = 200;

/// A statement with a mistake, with its line. It was left out, unless the [Fault] says what was read of it.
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

/// The messages whose identifiers need 29 bits and are not marked so in the file. They are read as 29-bit identifiers, as
/// other programs do: a note about the file, no [Problem].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unmarked {
    /// The line of the first.
    pub line: LineNumber,
    /// How many there are.
    pub messages: Count<Item, u32>,
}

impl fmt::Display for Unmarked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let line = self.line.get();
        match self.messages.get() {
            1 => write!(f, "The identifier in line {line} is above 0x7FF and not marked as 29 bits long; it is read as such")?,
            count => write!(
                f,
                "{count} identifiers, the first in line {line}, are above 0x7FF and not marked as 29 bits long; they are read as such"
            )?,
        }
        Ok(())
    }
}

/// The problems of a file, as they are found.
#[derive(Debug, Default)]
pub(crate) struct Problems {
    /// The first [PROBLEMS_MAX].
    pub(crate) kept: Vec<Problem>,
    /// How many more there are.
    pub(crate) more: Count<Item, u32>,
}

impl Problems {
    /// Notes `fault` in `line`.
    pub(crate) fn tell(&mut self, line: u32, fault: Fault) {
        let Ok(line) = LineNumber::try_new(line) else { return };
        if self.kept.len() < PROBLEMS_MAX {
            self.kept.push(Problem { line, fault });
        } else {
            self.more = self.more.saturating_add(Count::new(1));
        }
    }

    /// These and `others`, in the order of the lines.
    pub(crate) fn with(mut self, others: Self) -> Self {
        self.kept.extend(others.kept);
        self.kept.sort_by_key(|problem| problem.line.get());
        let over = self.kept.len().saturating_sub(PROBLEMS_MAX);
        self.kept.truncate(PROBLEMS_MAX);
        let over = Count::new(u32::try_from(over).unwrap_or(u32::MAX));
        self.more = self.more.saturating_add(others.more).saturating_add(over);
        self
    }
}

/// What is wrong with a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Something else should stand here.
    Expected(&'static str),
    /// The identifier is no CAN identifier.
    Identifier(u32),
    /// The signal is not in a message.
    NoMessage,
    /// The statement is about something that is not there.
    Unknown(Missing),
    /// Two messages have this identifier, or two tables or the same signal of a message this name; the first is kept.
    Twice(String),
    /// The signal of this name in the file is not as its message or its number needs it.
    Signal(String, SignalFault),
    /// The comment is about a signal and names none; its message has it.
    UnnamedComment,
    /// There are more of these than a file may have.
    TooMany(&'static str),
    /// The file is longer than a file may be; its end is left out.
    TooLong,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expected(what) => write!(f, "{what} should stand here"),
            Self::Identifier(id) => write!(f, "{id} is no CAN identifier"),
            Self::NoMessage => f.write_str("the signal stands in no message"),
            Self::Unknown(what) => fmt::Display::fmt(what, f),
            Self::Twice(name) => write!(f, "{name} is there twice; the first is kept"),
            Self::Signal(name, fault) => write!(f, "{name} {fault}"),
            Self::UnnamedComment => f.write_str("the comment names no signal; it stands with its message"),
            Self::TooMany(what) => write!(f, "too many {what}; this one is left out"),
            Self::TooLong => f.write_str("the file is too long; its end is left out"),
        }
    }
}

impl core::error::Error for Fault {}

/// What is wrong with a signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalFault {
    /// Another signal of its message with other bits has its name; it is kept under this one.
    Renamed(String),
    /// No frame of its message has room for it.
    Layout,
    /// It lies past the end that the file gives its message; it is kept, for a longer frame.
    PastEnd,
    /// It is said to be a float and has another length than one; it stays a whole number.
    FloatLength,
}

/// Says it after the name of the signal.
impl fmt::Display for SignalFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Renamed(now) => write!(f, "is there twice; the second is {now} here"),
            Self::Layout => f.write_str("does not fit into its message"),
            Self::PastEnd => f.write_str("lies past the end of its message; only a longer frame has it"),
            Self::FloatLength => f.write_str("has not the length of a float; it stays a whole number"),
        }
    }
}

/// What a statement names and the file does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// The file has no message of this identifier.
    Message(u32),
    /// The message has no signal of this name.
    Signal(String),
    /// The message has no selector of this name.
    Selector(String),
    /// The file has no table of values of this name.
    Table(String),
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message(id) => write!(f, "the file has no message {id}"),
            Self::Signal(name) => write!(f, "the message has no signal {name}"),
            Self::Selector(name) => write!(f, "the message has no selector {name}"),
            Self::Table(name) => write!(f, "the file has no table of values {name}"),
        }
    }
}
