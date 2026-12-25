//! The words of the contract `sw_data_api` and of the reader `sw_import_csv`, each way.
//!
//! The contract counts lines from 0 and the reader from 1, as an editor does. Only [line_in] and [line_out] cross that.

use super::message::{CHOICES_WHY_MAX, CellsOwned, FailureOwned, OutcomeOwned, REFUSED_TEXT_MAX, RefusedAtOwned, cut, rows};
use sw_data_api::{
    ColumnNameOwned, ColumnRoleOwned, CsvChoicesOwned, CsvColumnOwned, CsvDecimal, CsvEncoding, CsvKind, CsvQuote, CsvSeparator,
};
use sw_import_csv::{
    Block, CellCount, Cells, Choices, ColumnChoice, ColumnIndex, CsvError, DateForm, Decimal, Dialect, Encoding, Kind, Layout, LineNumber,
    Quote, RefusedCell, Report, Role, RowCount, Separator,
};
use ww_api::prelude::*;
use ww_si::units::{Item, Line};
use ww_si::{Count, Index, Minutes};

/// A line of the contract, 0 the first, as the reader counts it.
///
/// # Errors
///
/// [CsvError::Choices] for the one number that has no next.
pub(crate) fn line_in(line: Index<Line, u64>) -> Result<LineNumber, CsvError> {
    LineNumber::from_index(line).ok_or_else(|| refused("no text has so many lines"))
}

/// A line of the reader, 1 the first, as the contract counts it.
pub(crate) fn line_out(line: LineNumber) -> Index<Line, u64> {
    line.to_index()
}

fn refused(why: &str) -> CsvError {
    CsvError::Choices(why.to_owned())
}

/// A choice this version does not know: `the separator is of a later version`.
fn unknown(what: &str) -> CsvError {
    CsvError::Choices(format!("{what} is of a later version"))
}

/// The choices of a text to take in, as the reader has them, and checked.
///
/// # Errors
///
/// [CsvError::Choices], in words: no columns, a choice of a later version, more than one character where one stands,
/// or choices that contradict each other.
pub(crate) fn choices_in(choices: &CsvChoicesOwned) -> Result<Choices, CsvError> {
    if choices.columns.is_empty() {
        return Err(refused("the import names no columns: a preview guesses them"));
    }
    let choices = Choices {
        dialect: dialect_in(choices)?,
        layout: layout_in(choices)?,
        columns: choices.columns.iter().map(column_in).collect::<Result<_, _>>()?,
        utc_offset: Some(choices.utc_offset),
    };
    choices.check()?;
    Ok(choices)
}

/// How lines become cells; [choices_in] without the columns.
pub(crate) fn dialect_in(choices: &CsvChoicesOwned) -> Result<Dialect, CsvError> {
    Ok(Dialect {
        encoding: encoding_in(choices.encoding)?,
        separator: separator_in(choices.separator)?,
        quote: match choices.quote {
            CsvQuote::Double => Quote::Double,
            CsvQuote::Single => Quote::Single,
            CsvQuote::Off => Quote::Off,
            CsvQuote::Unknown(_) => return Err(unknown("the quote")),
        },
        decimal: match choices.decimal {
            CsvDecimal::Point => Decimal::Point,
            CsvDecimal::Comma => Decimal::Comma,
            CsvDecimal::Unknown(_) => return Err(unknown("the decimal sign")),
        },
        grouping: one_char(choices.grouping.as_ref(), "digits are grouped by one character")?,
        comment: one_char(choices.comment.as_ref(), "a comment begins with one character")?,
    })
}

/// Where the parts of the text are; [choices_in] without the columns.
pub(crate) fn layout_in(choices: &CsvChoicesOwned) -> Result<Layout, CsvError> {
    Ok(Layout {
        head: choices.head.map(line_in).transpose()?,
        units: choices.units.map(line_in).transpose()?,
        first: line_in(choices.first)?,
    })
}

fn one_char(text: Option<&MaxLen<String, 4>>, why: &str) -> Result<Option<char>, CsvError> {
    let Some(text) = text else {
        return Ok(None);
    };
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(only), None) => Ok(Some(only)),
        _ => Err(refused(why)),
    }
}

fn separator_in(separator: CsvSeparator) -> Result<Separator, CsvError> {
    match separator {
        CsvSeparator::Comma => Ok(Separator::Comma),
        CsvSeparator::Semicolon => Ok(Separator::Semicolon),
        CsvSeparator::Tab => Ok(Separator::Tab),
        CsvSeparator::Pipe => Ok(Separator::Pipe),
        CsvSeparator::Spaces => Ok(Separator::Spaces),
        CsvSeparator::Unknown(_) => Err(unknown("the separator")),
    }
}

fn separator_out(separator: Separator) -> CsvSeparator {
    match separator {
        Separator::Comma => CsvSeparator::Comma,
        Separator::Semicolon => CsvSeparator::Semicolon,
        Separator::Tab => CsvSeparator::Tab,
        Separator::Pipe => CsvSeparator::Pipe,
        Separator::Spaces => CsvSeparator::Spaces,
    }
}

fn encoding_in(encoding: CsvEncoding) -> Result<Encoding, CsvError> {
    match encoding {
        CsvEncoding::Utf8 => Ok(Encoding::Utf8),
        CsvEncoding::Utf16Le => Ok(Encoding::Utf16Le),
        CsvEncoding::Utf16Be => Ok(Encoding::Utf16Be),
        CsvEncoding::Windows1252 => Ok(Encoding::Windows1252),
        CsvEncoding::Unknown(_) => Err(unknown("the encoding")),
    }
}

fn encoding_out(encoding: Encoding) -> CsvEncoding {
    match encoding {
        Encoding::Utf8 => CsvEncoding::Utf8,
        Encoding::Utf16Le => CsvEncoding::Utf16Le,
        Encoding::Utf16Be => CsvEncoding::Utf16Be,
        Encoding::Windows1252 => CsvEncoding::Windows1252,
    }
}

fn kind_in(kind: CsvKind) -> Result<Kind, CsvError> {
    match kind {
        CsvKind::Number => Ok(Kind::Number),
        CsvKind::IsoDate => Ok(Kind::Date(DateForm::Iso)),
        CsvKind::DayFirstDate => Ok(Kind::Date(DateForm::DayFirst)),
        CsvKind::MonthFirstDate => Ok(Kind::Date(DateForm::MonthFirst)),
        CsvKind::Text => Ok(Kind::Text),
        CsvKind::UnixSeconds => Ok(Kind::Date(DateForm::UnixSeconds)),
        CsvKind::UnixMillis => Ok(Kind::Date(DateForm::UnixMillis)),
        CsvKind::Unknown(_) => Err(unknown("what a column holds")),
    }
}

fn kind_out(kind: Kind) -> CsvKind {
    match kind {
        Kind::Number => CsvKind::Number,
        Kind::Date(DateForm::Iso) => CsvKind::IsoDate,
        Kind::Date(DateForm::DayFirst) => CsvKind::DayFirstDate,
        Kind::Date(DateForm::MonthFirst) => CsvKind::MonthFirstDate,
        Kind::Date(DateForm::UnixSeconds) => CsvKind::UnixSeconds,
        Kind::Date(DateForm::UnixMillis) => CsvKind::UnixMillis,
        Kind::Text => CsvKind::Text,
    }
}

fn column_in(column: &CsvColumnOwned) -> Result<ColumnChoice, CsvError> {
    Ok(ColumnChoice {
        name: column.name.as_str().to_owned(),
        unit: column.unit.as_str().to_owned(),
        kind: kind_in(column.kind)?,
        role: match &column.role {
            ColumnRoleOwned::Independent => Role::Independent,
            ColumnRoleOwned::Measured => Role::Measured,
            ColumnRoleOwned::ErrorOf(of) => Role::ErrorOf(of.0.as_str().to_owned()),
            ColumnRoleOwned::Label => Role::Label,
            ColumnRoleOwned::Unknown(_) => return Err(unknown("the role of a column")),
        },
        kept: column.is_kept,
    })
}

fn column_out(column: &ColumnChoice) -> CsvColumnOwned {
    CsvColumnOwned {
        name: cut(&column.name),
        unit: cut(&column.unit),
        kind: kind_out(column.kind),
        role: match &column.role {
            Role::Independent => ColumnRoleOwned::Independent,
            Role::Measured => ColumnRoleOwned::Measured,
            Role::ErrorOf(of) => ColumnRoleOwned::ErrorOf(ColumnNameOwned(cut(of))),
            Role::Label => ColumnRoleOwned::Label,
        },
        is_kept: column.kept,
    }
}

/// Columns that were guessed, for the contract.
pub(crate) fn columns_out(columns: &[ColumnChoice]) -> MaxLen<Vec<CsvColumnOwned>, { sw_data_api::COLUMNS_MAX }> {
    MaxLen::new_unchecked(columns.iter().map(column_out).collect())
}

/// Choices that were guessed, for the contract. A clock nobody named counts as UTC there.
pub(crate) fn choices_out(choices: &Choices) -> CsvChoicesOwned {
    let Dialect { encoding, separator, quote, decimal, grouping, comment } = choices.dialect;
    let one = |c: char| cut(c.encode_utf8(&mut [0; 4]));
    CsvChoicesOwned {
        encoding: encoding_out(encoding),
        separator: separator_out(separator),
        quote: match quote {
            Quote::Double => CsvQuote::Double,
            Quote::Single => CsvQuote::Single,
            Quote::Off => CsvQuote::Off,
        },
        decimal: match decimal {
            Decimal::Point => CsvDecimal::Point,
            Decimal::Comma => CsvDecimal::Comma,
        },
        grouping: grouping.map(one),
        comment: comment.map(one),
        head: choices.layout.head.map(line_out),
        units: choices.layout.units.map(line_out),
        first: line_out(choices.layout.first),
        columns: columns_out(&choices.columns),
        utc_offset: choices.utc_offset.unwrap_or(Minutes::new(0)),
    }
}

/// Rows of the reader, for the app.
pub(crate) fn cells_out(block: Block) -> CellsOwned {
    let rows = Count::new(u32::try_from(block.len()).unwrap_or(u32::MAX));
    let (mut numbers, mut dates, mut texts) = (Vec::new(), Vec::new(), Vec::new());
    for column in block.columns {
        match column {
            Cells::Numbers(cells) => numbers.extend(cells),
            Cells::Dates(cells) => dates.extend(cells),
            // a text is cut nowhere: no line is as long as a message allows
            Cells::Texts(cells) => texts.extend(cells.into_iter().map(|cell| MaxLen::new_unchecked(cell.unwrap_or_default()))),
        }
    }
    CellsOwned {
        first: block.first,
        rows,
        numbers: MaxLen::new_unchecked(numbers),
        dates: MaxLen::new_unchecked(dates),
        texts: MaxLen::new_unchecked(texts),
    }
}

/// The report of the reader, for the app.
pub(crate) fn outcome_out(report: &Report) -> OutcomeOwned {
    let items = |cells: CellCount| Count::<Item, u64>::new(cells.get());
    let refused = report.first_refused.iter().map(|cell| RefusedAtOwned {
        line: line_out(cell.line),
        column: Index::new(cell.column.get()),
        text: cut::<REFUSED_TEXT_MAX>(&cell.text),
    });
    OutcomeOwned {
        rows: report.rows,
        missing: items(report.missing),
        refused: items(report.refused),
        first_refused: MaxLen::new_unchecked(refused.collect()),
        short: report.short,
        long: report.long,
        without_zone: items(report.without_zone),
        not_text: report.not_text,
        first_not_text: report.first_not_text.map(line_out),
    }
}

/// The report the process gave, once it goes with the `had` rows that came of `choices`.
///
/// # Errors
///
/// What cannot be about it, in words.
pub(crate) fn outcome_in(outcome: &OutcomeOwned, had: RowCount, choices: &Choices) -> Result<Report, String> {
    if outcome.rows != had {
        return Err(format!("it gave {} rows and reports {}", had.get(), outcome.rows.get()));
    }
    let cells = CellCount::new(had.get().saturating_mul(rows(choices.columns.len()).get()));
    let count = |items: Count<Item, u64>| Some(CellCount::new(items.get())).filter(|count| *count <= cells);
    let (Some(missing), Some(refused), Some(without_zone)) = (count(outcome.missing), count(outcome.refused), count(outcome.without_zone))
    else {
        return Err("it reports more cells than the table has".to_owned());
    };
    if outcome.short > had || outcome.long > had || outcome.first_refused.len() as u64 > refused.get() {
        return Err("its report contradicts itself".to_owned());
    }
    let first_refused = outcome.first_refused.iter().map(|cell| {
        let is_column = choices.columns.len() as u64 > u64::from(cell.column.get());
        let line = line_in(cell.line).ok().filter(|_| is_column)?;
        Some(RefusedCell {
            line,
            column: ColumnIndex::new(cell.column.get()),
            text: cell.text.as_str().to_owned(),
        })
    });
    let first_refused = first_refused.collect::<Option<Vec<_>>>().ok_or("it reports a cell where none can be")?;
    let first_not_text = outcome.first_not_text.map(line_in).transpose().map_err(|error| error.to_string())?;
    Ok(Report {
        rows: had,
        missing,
        refused,
        first_refused,
        short: outcome.short,
        long: outcome.long,
        without_zone,
        not_text: outcome.not_text,
        first_not_text,
    })
}

/// Why a text cannot be read, for the app.
pub(crate) fn failure_out(error: &CsvError) -> FailureOwned {
    match error {
        CsvError::Empty => FailureOwned::Empty,
        CsvError::SampleShort => FailureOwned::SampleShort,
        CsvError::NotText { line, encoding } => FailureOwned::NotText { line: line_out(*line), encoding: encoding_out(*encoding) },
        CsvError::LineTooLong { line } => FailureOwned::LineTooLong { line: line_out(*line) },
        CsvError::TooManyColumns { line } => FailureOwned::TooManyColumns { line: line_out(*line) },
        CsvError::OpenQuote { line } => FailureOwned::OpenQuote { line: line_out(*line) },
        // the reader may learn other reasons; their words do then
        other => FailureOwned::Choices { why: cut::<CHOICES_WHY_MAX>(&other.to_string()) },
    }
}

/// Why the process says a text cannot be read.
///
/// # Errors
///
/// [CsvError::Choices] where what it says is no reason of this version.
pub(crate) fn failure_in(failure: FailureOwned) -> Result<CsvError, CsvError> {
    match failure {
        FailureOwned::Empty => Ok(CsvError::Empty),
        FailureOwned::SampleShort => Ok(CsvError::SampleShort),
        FailureOwned::NotText { line, encoding } => not_text_in(line, encoding),
        FailureOwned::LineTooLong { line } => line_in(line).map(|line| CsvError::LineTooLong { line }),
        FailureOwned::TooManyColumns { line } => line_in(line).map(|line| CsvError::TooManyColumns { line }),
        FailureOwned::OpenQuote { line } => line_in(line).map(|line| CsvError::OpenQuote { line }),
        FailureOwned::Choices { why } => Ok(CsvError::Choices(why.into_inner())),
        FailureOwned::Unknown(_) => Err(unknown("the reason")),
    }
}

fn not_text_in(line: Index<Line, u64>, encoding: CsvEncoding) -> Result<CsvError, CsvError> {
    Ok(CsvError::NotText { line: line_in(line)?, encoding: encoding_in(encoding)? })
}
