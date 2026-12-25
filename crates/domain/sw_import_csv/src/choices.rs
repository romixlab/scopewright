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
    /// Its byte.
    pub(crate) fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
            Self::Pipe => b'|',
            Self::Spaces => b' ',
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

/// How the bytes are text.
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
    /// What groups the digits before the decimals, `.` in `1.234,5`; None for nothing.
    pub grouping: Option<char>,
    /// What a line begins with that is no row, `#`; None for no such lines. An ASCII character.
    pub comment: Option<char>,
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

/// How a date is written. A time after it is `14:03`, `14:03:05` or with decimals, after a space or a `T`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateForm {
    /// `2026-12-25 14:03:05.25`, also with `Z` or `+01:00` behind.
    Iso,
    /// `25.12.2026` or `25/12/2026`.
    DayFirst,
    /// `12/25/2026`.
    MonthFirst,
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
    /// The symbol of its unit as the file writes it, `V`; empty for none. Whoever makes the table reads it.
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
    /// The clock of dates that do not say theirs.
    pub utc_offset: UtcOffset,
}

fn refused(why: String) -> Result<(), CsvError> {
    Err(CsvError::Choices(why))
}

/// The names of the columns `kept`, each once and none empty.
fn names_of<'a>(kept: &[&'a ColumnChoice]) -> Result<HashSet<&'a str>, CsvError> {
    let mut names = HashSet::new();
    for column in kept {
        if column.name.trim().is_empty() || column.name.len() > NAME_BYTES_MAX {
            return Err(CsvError::Choices(format!("a column's name has 1 to {NAME_BYTES_MAX} bytes")));
        }
        if !names.insert(column.name.as_str()) {
            return Err(CsvError::Choices(format!("two columns are named {:?}", column.name)));
        }
    }
    Ok(names)
}

impl Choices {
    /// Whether a file can be read so. [Reader::new](crate::Reader::new) checks it too; a window asks after each change.
    pub fn check(&self) -> Result<(), CsvError> {
        self.check_dialect()?;
        self.check_layout()?;
        self.check_columns()
    }

    fn check_layout(&self) -> Result<(), CsvError> {
        let above = |line: Option<LineNumber>| line.is_none_or(|line| line.get() < self.layout.first.get());
        if !above(self.layout.head) || !above(self.layout.units) {
            return refused("the head and the units stand above the first row".into());
        }
        Ok(())
    }

    fn check_columns(&self) -> Result<(), CsvError> {
        if self.columns.len() > COLUMNS_MAX {
            return refused(format!("a table has {COLUMNS_MAX} columns at most"));
        }
        let kept: Vec<_> = self.columns.iter().filter(|c| c.kept).collect();
        if kept.is_empty() {
            return refused("no column is kept".into());
        }
        let names = names_of(&kept)?;
        for column in kept {
            if let Role::ErrorOf(of) = &column.role
                && (!names.contains(of.as_str()) || *of == column.name)
            {
                return refused(format!("{:?} is the error of {of:?}, which is no other column kept", column.name));
            }
        }
        Ok(())
    }

    fn check_dialect(&self) -> Result<(), CsvError> {
        let Dialect { separator, decimal, grouping, comment, .. } = self.dialect;
        let mark = if decimal == Decimal::Comma { ',' } else { '.' };
        if decimal == Decimal::Comma && separator == Separator::Comma {
            return Err(CsvError::Choices("a comma can't stand between cells and before decimals".into()));
        }
        if grouping.is_some_and(|g| g == mark || g.is_ascii_digit() || g == char::from(separator.byte())) {
            return Err(CsvError::Choices("the digits are grouped by a character of its own".into()));
        }
        if comment.is_some_and(|c| !c.is_ascii() || c.is_ascii_control() || c == char::from(separator.byte())) {
            return Err(CsvError::Choices("a comment begins with an ASCII character of its own".into()));
        }
        Ok(())
    }
}
