//! The settings of the reader: every choice of how a text is read, each guessed where it is not set.

use eventfull_reader_module::{Group, Refused};
use shrink_wrap::prelude::*;
use sw_import_csv::{COLUMNS_MAX, DateForm, Decimal, Encoding, Given, Kind, LineNumber, Part, Quote, Separator};
use ww_si::units::{Item, Line};
use ww_si::{IndexFrom1, Minutes};

/// The furthest a clock may be ahead of UTC or behind it: just under 26 hours, as far as a date can be shifted.
const UTC_OFFSET_MAX: Minutes<i16> = Minutes::new(26 * 60 - 1);

// spirit-level: allow(dead-pub) the module gives it by its group; a caller fills it from the model
/// How a text is read as a table. What is not set is guessed.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq, Eq, Default))]
pub struct CsvSettings<'i> {
    /// How the bytes are text.
    pub encoding: Option<CsvEncoding>,
    /// What stands between two cells.
    pub separator: Option<CsvSeparator>,
    /// What a cell with separators or line ends in it stands between.
    pub quote: Option<CsvQuote>,
    /// What stands before the decimals of a number.
    pub decimal: Option<CsvDecimal>,
    /// What groups the digits before the decimals, `.` in `1.234,5`: one character. Empty for nothing.
    pub grouping: Option<&'i str>,
    /// What a line begins with that is no row, such as `#`: one ASCII character. Empty where every line is one.
    pub comment: Option<&'i str>,
    /// The line with the names of the columns.
    pub head: Option<CsvLine>,
    /// The line with the units, where they have one of their own.
    pub units: Option<CsvLine>,
    /// The line of the first row, 1 the first of the file. What is above it is not read.
    pub first: Option<IndexFrom1<Line, u64>>,
    /// How far the clock of dates that name no zone is ahead of UTC. Not set, they are read as UTC, and the reader says so.
    pub utc_offset: Option<Minutes<i16>>,
    /// Corrections of columns, each column at most once. The others stay as they are guessed.
    pub columns: RefVec<'i, CsvColumn<'i>>,
}

/// How the bytes are text.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum CsvEncoding {
    /// UTF-8.
    Utf8,
    /// UTF-16, the low byte first.
    Utf16Le,
    /// UTF-16, the high byte first.
    Utf16Be,
    /// Windows-1252, of older programs in western Europe.
    Windows1252,
}

/// What stands between two cells.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum CsvSeparator {
    /// `,`
    Comma,
    /// `;`
    Semicolon,
    /// A tab.
    Tab,
    /// `|`
    Pipe,
    /// One space or more: columns lined up by hand.
    Spaces,
}

/// What a cell with separators or line ends in it stands between.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum CsvQuote {
    /// `"`
    Double,
    /// `'`
    Single,
    /// Nothing: a quote is a character like any other.
    Off,
}

/// What stands before the decimals of a number.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum CsvDecimal {
    /// `1.5`
    Point,
    /// `1,5`
    Comma,
}

/// A line that a file may also do without.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum CsvLine {
    /// The file has none.
    Absent,
    /// This line, 1 the first of the file.
    At(IndexFrom1<Line, u64>),
}

/// A correction of one column. What is not set stays as it is guessed.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq, Eq))]
pub struct CsvColumn<'i> {
    /// Which column of the file it is, 1 the leftmost.
    pub column: IndexFrom1<Item, u16>,
    /// Its name in the table, without the unit.
    pub name: Option<&'i str>,
    /// The symbol of its unit, empty for none. Only numbers have one.
    pub unit: Option<&'i str>,
    /// What its cells are.
    pub kind: Option<CsvKind>,
    /// What it is to the others.
    pub role: Option<CsvRole<'i>>,
    /// Whether it goes into the table.
    pub kept: Option<bool>,
}

/// What the cells of a column are.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum CsvKind {
    /// Numbers.
    Number,
    /// Dates as `2026-12-25 14:03:05.25`.
    IsoDate,
    /// Dates as `25.12.2026` or `25/12/2026`.
    DayFirstDate,
    /// Dates as `12/25/2026`.
    MonthFirstDate,
    /// Dates as seconds since 1970 in UTC.
    UnixSeconds,
    /// Dates as milliseconds since 1970 in UTC.
    UnixMillis,
    /// Text, as it is written.
    Text,
}

/// What a column is to the others.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum CsvRole<'i> {
    /// It was set, and the others follow it.
    Independent,
    /// It was measured or worked out.
    Measured,
    /// It says how far another column may be off, plus and minus.
    ErrorOf(
        /// The name the other column has in the table.
        &'i str,
    ),
    /// It names the row.
    Label,
}

fn newer() -> String {
    "This version does not know the choice.".to_owned()
}

impl Group for CsvSettingsOwned {
    const ID: &'static str = "tech.vhrd.scopewright-readers.csv";
    const LABEL: &'static str = "CSV";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::csv::settings::CsvSettings);

    fn check(&self) -> Result<(), (&'static str, String)> {
        self.given()?;
        if self
            .utc_offset
            .is_some_and(|ahead| ahead.value.unsigned_abs() > UTC_OFFSET_MAX.value.unsigned_abs())
        {
            return Err(("utc_offset", format!("A clock is at most {} min ahead of UTC or behind it.", UTC_OFFSET_MAX.value)));
        }
        self.check_columns()
    }
}

impl CsvSettingsOwned {
    /// The choices of the text that are set.
    ///
    /// # Errors
    ///
    /// The first field that says what this version does not know, or more than one character where one stands.
    pub(super) fn given(&self) -> Result<Given, (&'static str, String)> {
        Ok(Given {
            encoding: self.encoding.map(encoding_in).transpose()?,
            separator: self.separator.map(separator_in).transpose()?,
            quote: self.quote.map(quote_in).transpose()?,
            decimal: self.decimal.map(decimal_in).transpose()?,
            grouping: one_char(self.grouping.as_deref(), ("grouping", "Digits are grouped by one character."))?,
            comment: one_char(self.comment.as_deref(), ("comment", "A comment begins with one character."))?,
            head: line_in(self.head, "head")?,
            units: line_in(self.units, "units")?,
            first: self.first,
        })
    }

    fn check_columns(&self) -> Result<(), (&'static str, String)> {
        const FIELD: &str = "columns";
        if self.columns.len() > COLUMNS_MAX {
            return Err((FIELD, format!("A table has {COLUMNS_MAX} columns at most.")));
        }
        let mut places: Vec<u16> = self.columns.iter().map(|column| column.column.get()).collect();
        places.sort_unstable();
        let twice = places.windows(2).find_map(|two| match two {
            [one, other] if one == other => Some(one),
            _ => None,
        });
        if let Some(place) = twice {
            return Err((FIELD, format!("Column {place} is corrected twice.")));
        }
        let is_newer = |column: &CsvColumnOwned| {
            matches!(column.kind, Some(CsvKind::Unknown(_))) || matches!(column.role, Some(CsvRoleOwned::Unknown(_)))
        };
        if self.columns.iter().any(is_newer) {
            return Err((FIELD, newer()));
        }
        Ok(())
    }
}

/// The refusal of `part` of the correction at `at` in the list.
pub(super) fn of_column(at: usize, part: &str, reason: impl Into<String>) -> Refused {
    Refused::of::<CsvSettingsOwned>(&format!("columns[{at}].{part}"), reason)
}

fn encoding_in(encoding: CsvEncoding) -> Result<Encoding, (&'static str, String)> {
    Ok(match encoding {
        CsvEncoding::Utf8 => Encoding::Utf8,
        CsvEncoding::Utf16Le => Encoding::Utf16Le,
        CsvEncoding::Utf16Be => Encoding::Utf16Be,
        CsvEncoding::Windows1252 => Encoding::Windows1252,
        CsvEncoding::Unknown(_) => return Err(("encoding", newer())),
    })
}

fn separator_in(separator: CsvSeparator) -> Result<Separator, (&'static str, String)> {
    Ok(match separator {
        CsvSeparator::Comma => Separator::Comma,
        CsvSeparator::Semicolon => Separator::Semicolon,
        CsvSeparator::Tab => Separator::Tab,
        CsvSeparator::Pipe => Separator::Pipe,
        CsvSeparator::Spaces => Separator::Spaces,
        CsvSeparator::Unknown(_) => return Err(("separator", newer())),
    })
}

fn quote_in(quote: CsvQuote) -> Result<Quote, (&'static str, String)> {
    Ok(match quote {
        CsvQuote::Double => Quote::Double,
        CsvQuote::Single => Quote::Single,
        CsvQuote::Off => Quote::Off,
        CsvQuote::Unknown(_) => return Err(("quote", newer())),
    })
}

fn decimal_in(decimal: CsvDecimal) -> Result<Decimal, (&'static str, String)> {
    Ok(match decimal {
        CsvDecimal::Point => Decimal::Point,
        CsvDecimal::Comma => Decimal::Comma,
        CsvDecimal::Unknown(_) => return Err(("decimal", newer())),
    })
}

fn line_in(line: Option<CsvLine>, field: &'static str) -> Result<Part<LineNumber>, (&'static str, String)> {
    match line {
        None => Ok(Part::Guess),
        Some(CsvLine::Absent) => Ok(Part::Absent),
        Some(CsvLine::At(line)) => Ok(Part::Is(line)),
        Some(CsvLine::Unknown(_)) => Err((field, newer())),
    }
}

fn one_char(text: Option<&str>, (field, why): (&'static str, &str)) -> Result<Part<char>, (&'static str, String)> {
    let Some(text) = text else {
        return Ok(Part::Guess);
    };
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (None, _) => Ok(Part::Absent),
        (Some(only), None) => Ok(Part::Is(only)),
        _ => Err((field, why.to_owned())),
    }
}

/// What the reader calls the kind; None for one of a later version, which [Group::check] refuses.
pub(super) fn kind_in(kind: CsvKind) -> Option<Kind> {
    Some(match kind {
        CsvKind::Number => Kind::Number,
        CsvKind::IsoDate => Kind::Date(DateForm::Iso),
        CsvKind::DayFirstDate => Kind::Date(DateForm::DayFirst),
        CsvKind::MonthFirstDate => Kind::Date(DateForm::MonthFirst),
        CsvKind::UnixSeconds => Kind::Date(DateForm::UnixSeconds),
        CsvKind::UnixMillis => Kind::Date(DateForm::UnixMillis),
        CsvKind::Text => Kind::Text,
        CsvKind::Unknown(_) => return None,
    })
}
