//! What a person or a script has said already, so a guess leaves it alone.

use crate::{Decimal, Encoding, LineNumber, Quote, Separator};

/// A choice a file may also do without: a line of names, a character that begins comments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Part<T> {
    /// Nobody said, so it is guessed.
    #[default]
    Guess,
    /// The file has none.
    Absent,
    /// This one.
    Is(T),
}

impl<T> Part<T> {
    /// Whether nobody said.
    pub fn is_guess(&self) -> bool {
        matches!(self, Self::Guess)
    }

    /// What was said, else what `guess` finds.
    pub(super) fn or_guess(self, guess: impl FnOnce() -> Option<T>) -> Option<T> {
        match self {
            Self::Guess => guess(),
            Self::Absent => None,
            Self::Is(this) => Some(this),
        }
    }
}

/// The choices already made. The others are guessed, each beside those that are made: a comma before the decimals leaves
/// no comma between the cells.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Given {
    /// How the bytes are text.
    pub encoding: Option<Encoding>,
    /// What stands between two cells.
    pub separator: Option<Separator>,
    /// What a cell may stand in.
    pub quote: Option<Quote>,
    /// What stands before the decimals.
    pub decimal: Option<Decimal>,
    /// What stands between each three digits before the decimals.
    pub grouping: Part<char>,
    /// What a line begins with that is no row.
    pub comment: Part<char>,
    /// The line with the names.
    pub head: Part<LineNumber>,
    /// The line with the units.
    pub units: Part<LineNumber>,
    /// The line of the first row.
    pub first: Option<LineNumber>,
}

impl Given {
    /// Whether nobody said where a part of the file is.
    pub(super) fn has_no_layout(&self) -> bool {
        self.head.is_guess() && self.units.is_guess() && self.first.is_none()
    }

    /// The decimal sign to try separators beside: digits grouped by a point have a comma before their decimals.
    pub(super) fn likely_decimal(&self) -> Decimal {
        self.decimal.unwrap_or(match self.grouping {
            Part::Is('.') => Decimal::Comma,
            _ => Decimal::Point,
        })
    }
}
