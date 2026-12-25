//! How a text is read as a table: what is guessed, shown and corrected.

use std::collections::HashSet;
use std::fmt;

use exact_units::IndexFrom1;
use exact_units::Minutes;
use exact_units::units::Line;

use crate::CsvError;

/// A line of the file as an editor numbers it, 1 the first.
pub type LineNumber = IndexFrom1<Line, u64>;

/// How far a clock is ahead of UTC: 60 min for Berlin in winter.
pub type UtcOffset = Minutes<i16>;

/// The most columns a table has.
pub const COLUMNS_MAX: usize = 4096;
/// The most bytes a column's name has.
pub const NAME_BYTES_MAX: usize = 255;
/// The most bytes the symbol of a column's unit has.
pub const UNIT_BYTES_MAX: usize = 64;

/// What stands between two cells.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Separator {
    /// `,`
    #[default]
    Comma,
    /// `;`
    Semicolon,
    /// A tab.
    Tab,
    /// `|`
    Pipe,
    /// One space or more, also before the first cell: columns lined up by hand.
    Spaces,
}

impl Separator {
    /// Its character.
    pub(crate) fn char(self) -> char {
        match self {
            Self::Comma => ',',
            Self::Semicolon => ';',
            Self::Tab => '\t',
            Self::Pipe => '|',
            Self::Spaces => ' ',
        }
    }
}

/// What a cell with separators or line ends in it stands between; doubled inside, it is itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Quote {
    /// `"`
    #[default]
    Double,
    /// `'`
    Single,
    /// None: a quote is a character like any other.
    Off,
}

/// What stands before the decimals of a number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Decimal {
    /// `1.5`
    #[default]
    Point,
    /// `1,5`
    Comma,
}

/// How the bytes are text. A mark at the start of a file is no part of the text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8, with or without its mark at the start.
    #[default]
    Utf8,
    /// UTF-16, the low byte first: "Unicode text" of a spreadsheet.
    Utf16Le,
    /// UTF-16, the high byte first.
    Utf16Be,
    /// Windows-1252, of older programs in western Europe.
    Windows1252,
}

/// Its name: `UTF-8`.
impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Windows1252 => "Windows-1252",
        })
    }
}

/// How lines become cells and cells numbers. A line ends with a line feed, a carriage return or both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Dialect {
    /// How the bytes are text.
    pub encoding: Encoding,
    /// What stands between two cells.
    pub separator: Separator,
    /// What a cell may stand in.
    pub quote: Quote,
    /// What stands before the decimals.
    pub decimal: Decimal,
    /// What stands between each three digits before the decimals, `.` in `1.234,5`; None for nothing. A number
    /// without it is read as well, one grouped in another way is not.
    pub grouping: Option<char>,
    /// What a line begins with that is no row, `#`; None for no such lines. An ASCII character.
    pub comment: Option<char>,
}

impl Dialect {
    /// Whether no character has two meanings.
    pub(crate) fn check(&self) -> Result<(), Contradiction> {
        let Self { separator, quote, decimal, grouping, comment, .. } = *self;
        if decimal == Decimal::Comma && separator == Separator::Comma {
            return refused(ChoicePart::Decimal, "a comma can't stand between cells and before decimals".into());
        }
        // between quotes a separator may group digits: "1,234.5"
        let apart = |g: char| g != separator.char() || quote != Quote::Off;
        if !grouping.is_none_or(|g| decimal.may_group(g) && apart(g)) {
            return refused(ChoicePart::Grouping, "the digits are grouped by a character of its own".into());
        }
        let begins_comment = |c: char| c.is_ascii() && !c.is_ascii_control() && c != separator.char();
        if !comment.is_none_or(begins_comment) {
            return refused(ChoicePart::Comment, "a comment begins with an ASCII character of its own".into());
        }
        Ok(())
    }
}

/// Where the parts of the file are. A line without a character is never a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// The line with the names; None where the file has none.
    pub head: Option<LineNumber>,
    /// The line with the units, where they have one of their own.
    pub units: Option<LineNumber>,
    /// The line of the first row, or one before it that is no row. What is above it is not read.
    pub first: LineNumber,
}

/// How a date is written. A time after it is `14:03`, `14:03:05` or with decimals, or `2:03 PM`, after a space or a `T`.
///
/// A zone may stand behind the time: `Z`, `UTC`, `GMT` or `+01:00`. A date finer than a nanosecond is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateForm {
    /// `2026-12-25 14:03:05.25`.
    Iso,
    /// `25.12.2026` or `25/12/2026`.
    DayFirst,
    /// `12/25/2026`.
    MonthFirst,
    /// `1798207385.25`: seconds since 1970 in UTC, written as the numbers of the file are.
    UnixSeconds,
    /// `1798207385250`: milliseconds since 1970 in UTC.
    UnixMillis,
}

/// What the cells of a column are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Numbers, each the nearest 64-bit float of what is written.
    Number,
    /// Dates in this form.
    Date(DateForm),
    /// Text, as it is written.
    Text,
}

/// What a column is to the others.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Role {
    /// It was set, and the others follow it: the load current of a sweep.
    Independent,
    /// It was measured or worked out.
    #[default]
    Measured,
    /// It says how far the column of this name may be off, plus and minus.
    ErrorOf(String),
    /// It names the row: a board, a note.
    Label,
}

/// One column of the file, and what becomes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnChoice {
    /// Its name in the table, without the unit: `Vin` for a head of `Vin (V)`.
    pub name: String,
    /// The symbol of its unit as the file writes it, `V`, at most [UNIT_BYTES_MAX] bytes; empty for none. Whoever makes the table reads it.
    pub unit: String,
    /// What its cells are.
    pub kind: Kind,
    /// What it is to the others.
    pub role: Role,
    /// Whether it goes into the table; one that does not is skipped, and the columns after it keep their place here.
    pub kept: bool,
}

/// How a file is read: the guess, corrected by a person or given by a script. Plain values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    /// How lines become cells and cells numbers.
    pub dialect: Dialect,
    /// Where head, units and rows are.
    pub layout: Layout,
    /// A choice per column of the file, from the left.
    pub columns: Vec<ColumnChoice>,
    /// The clock of dates that name no zone. None where nobody knows it: such a date stays without a zone, and its
    /// number counts from the start of 1970 on that clock, whichever it was. The report says how many there are.
    pub utc_offset: Option<UtcOffset>,
}

/// A part of the choices that a refusal is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChoicePart {
    /// What stands before the decimals, beside what stands between the cells.
    Decimal,
    /// What groups the digits.
    Grouping,
    /// What begins a comment.
    Comment,
    /// The line of the names.
    Head,
    /// The line of the units.
    Units,
    /// The columns.
    Columns,
}

/// Why no file can be read with some choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contradiction {
    /// The part to change.
    pub part: ChoicePart,
    /// What is wrong with it: `two columns are named "gain"`.
    pub why: String,
}

impl From<Contradiction> for CsvError {
    fn from(contradiction: Contradiction) -> Self {
        Self::Choices(contradiction.why)
    }
}

fn refused(part: ChoicePart, why: String) -> Result<(), Contradiction> {
    Err(Contradiction { part, why })
}

/// The names of the columns `kept`, each once and none empty.
fn names_of<'a>(kept: &[&'a ColumnChoice]) -> Result<HashSet<&'a str>, Contradiction> {
    let part = ChoicePart::Columns;
    let mut names = HashSet::new();
    for column in kept {
        if column.name.trim().is_empty() || column.name.len() > NAME_BYTES_MAX {
            return Err(Contradiction {
                part,
                why: format!("a column's name has 1 to {NAME_BYTES_MAX} bytes"),
            });
        }
        if !names.insert(column.name.as_str()) {
            return Err(Contradiction { part, why: format!("two columns are named {:?}", column.name) });
        }
    }
    Ok(names)
}

impl Choices {
    /// Whether a file can be read so. [Reader::new](crate::Reader::new) checks it too; a window asks after each change.
    pub fn check(&self) -> Result<(), CsvError> {
        Ok(self.fit()?)
    }

    /// What [Self::check] refuses, with the part of the choices it is about.
    pub fn contradiction(&self) -> Option<Contradiction> {
        self.fit().err()
    }

    fn fit(&self) -> Result<(), Contradiction> {
        self.dialect.check()?;
        self.check_layout()?;
        self.check_columns()
    }

    fn check_layout(&self) -> Result<(), Contradiction> {
        for (part, line) in [(ChoicePart::Head, self.layout.head), (ChoicePart::Units, self.layout.units)] {
            if line.is_some_and(|line| line.get() >= self.layout.first.get()) {
                return refused(part, "the head and the units stand above the first row".into());
            }
        }
        Ok(())
    }

    fn check_columns(&self) -> Result<(), Contradiction> {
        if self.columns.len() > COLUMNS_MAX {
            return refused(ChoicePart::Columns, format!("a table has {COLUMNS_MAX} columns at most"));
        }
        let kept: Vec<_> = self.columns.iter().filter(|c| c.kept).collect();
        if kept.is_empty() {
            return refused(ChoicePart::Columns, "no column is kept".into());
        }
        let names = names_of(&kept)?;
        for column in kept {
            if column.unit.len() > UNIT_BYTES_MAX {
                return refused(ChoicePart::Columns, format!("the unit of a column has {UNIT_BYTES_MAX} bytes at most"));
            }
            if let Role::ErrorOf(of) = &column.role
                && (!names.contains(of.as_str()) || *of == column.name)
            {
                return refused(
                    ChoicePart::Columns,
                    format!("{:?} is the error of {of:?}, which is no other column kept", column.name),
                );
            }
        }
        Ok(())
    }
}
