//! What a file looks like, with the reason of each guess.

use std::collections::{BTreeMap, HashSet};

use crate::number::{date, is_missing, number};
use crate::read::ColumnIndex;
use crate::split::{Record, Splitter, line_after};
use crate::{Choices, ColumnChoice, CsvError, DateForm, Decimal, Dialect, Kind, Layout, NAME_BYTES_MAX, Quote, Role, Separator, UtcOffset};

/// The first bytes of a file. 64 KiB show enough of most.
#[derive(Debug, Clone, Copy)]
pub struct Sample<'a> {
    /// The bytes, from the file's first.
    pub bytes: &'a [u8],
    /// Whether they are the whole file: else its last line may be cut off, and is left out.
    pub whole: bool,
}

impl Sample<'_> {
    /// Its rows, comments and empty lines left out.
    pub(crate) fn records(&self, mut splitter: Splitter) -> Result<Vec<Record>, CsvError> {
        let mut records = Vec::new();
        splitter.push(self.bytes, |record| records.push(record))?;
        if self.whole {
            records.extend(splitter.finish()?);
        }
        Ok(records)
    }
}

/// How a file seems to be read. The choices are ready to read it with, corrected or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guessed {
    /// The choices.
    pub choices: Choices,
    /// Why each was made.
    pub why: Why,
    /// The column that says when each row was taken, where one does: the file may be a track instead of a table.
    pub times: Option<TimeColumn>,
}

/// A column of times.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeColumn {
    /// The column.
    pub column: ColumnIndex,
    /// Why it seems to be one: `the column holds dates`.
    pub why: String,
}

/// Why the choices are what they are: each a few words for a tooltip.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Why {
    /// The encoding.
    pub encoding: String,
    /// The separator.
    pub separator: String,
    /// The decimal sign.
    pub decimal: String,
    /// The head, or that there is none.
    pub head: String,
    /// Where the units come from.
    pub units: String,
    /// A reason per column of the file.
    pub columns: Vec<ColumnWhy>,
}

/// Why a column is what it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnWhy {
    /// What its cells are.
    pub kind: String,
    /// What it is to the others.
    pub role: String,
}

/// Looks at the first bytes of a file.
///
/// An error for a file without values and for one that is no text. Every other text is a table of some kind, if only of
/// one column of text.
pub fn guess(sample: Sample<'_>) -> Result<Guessed, CsvError> {
    let (dialect, records, separator) = split_best(sample)?;
    let width = usual_width(&records).ok_or(CsvError::Empty)?;
    // what stands above the first line of the usual width is no part of the table
    let table: Vec<&Record> = records.iter().skip_while(|r| r.cells.len() != width).collect();
    let (decimal, decimal_why) = decimal_of(&table, dialect.separator);
    let dialect = Dialect { decimal, ..dialect };
    let Parts { head, units, rows } = parts_of(&table, &dialect);
    let above = units.or(head).map(|r| r.line.get());
    let first = rows.first().map_or_else(|| line_after(above.unwrap_or(0)), |r| r.line);
    let mut names = names_of(head, units, width);
    let mut why = Why {
        encoding: "the bytes are UTF-8 text".into(),
        separator,
        decimal: decimal_why.into(),
        head: match head {
            Some(head) => format!("line {} has no number", head.line.get()),
            None => "the first line has values, or no line has a number".into(),
        },
        units: match units {
            Some(units) => format!("line {} has units alone", units.line.get()),
            None => "in brackets behind the names".into(),
        },
        columns: Vec::with_capacity(width),
    };
    let mut columns = Vec::with_capacity(width);
    for at in 0..width {
        let cells = || rows.iter().filter_map(move |r| r.cells.get(at)).map(String::as_str).filter(|c| !is_missing(c));
        let (kind, kind_why) = kind_of(cells, &dialect);
        let set = columns.iter().any(|c: &ColumnChoice| c.role == Role::Independent);
        let (role, role_why) = role_of(kind, !set && at == 0 && one_way(cells().filter_map(|c| number(c, &dialect))));
        let (name, unit) = names.next().unwrap_or_default();
        columns.push(ColumnChoice { name, unit, kind, role, kept: true });
        why.columns.push(ColumnWhy { kind: kind_why, role: role_why.into() });
    }
    let times = times_of(&columns);
    let layout = Layout { head: head.map(|r| r.line), units: units.map(|r| r.line), first };
    Ok(Guessed {
        choices: Choices { dialect, layout, columns, utc_offset: UtcOffset::new(0) },
        why,
        times,
    })
}

/// The lines of a table by what they are.
struct Parts<'a> {
    head: Option<&'a Record>,
    units: Option<&'a Record>,
    rows: &'a [&'a Record],
}

/// Finds the head, a first line without a value above some with one, and a line of units under it.
fn parts_of<'a>(table: &'a [&'a Record], dialect: &Dialect) -> Parts<'a> {
    let is_value = |text: &String| number(text, dialect).is_some() || date_form(std::iter::once(text.as_str())).is_some();
    let has_values = |record: &Record| record.cells.iter().any(is_value);
    let words = |record: &&&Record| !has_values(record) && record.cells.iter().any(|c| !c.is_empty());
    let any = table.iter().any(|record| has_values(record));
    let head = table.first().filter(|_| any).filter(words).copied();
    let units = head.and_then(|_| table.get(1)).filter(words).filter(|r| are_units(r)).copied();
    let rows = table.get(usize::from(head.is_some()) + usize::from(units.is_some())..).unwrap_or_default();
    Parts { head, units, rows }
}

/// The dialect whose separator gives the most lines of one width, its rows, and why.
fn split_best(sample: Sample<'_>) -> Result<(Dialect, Vec<Record>, String), CsvError> {
    let first = sample.bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(sample.bytes);
    let comment = first.iter().find(|b| !b.is_ascii_whitespace()).filter(|b| matches!(b, b'#' | b'%'));
    let mut best: Option<(usize, usize, Dialect, Vec<Record>)> = None;
    let mut failed = None;
    // earlier ones win a tie; a comma comes after those that decimal commas may stand beside
    for separator in [
        Separator::Tab,
        Separator::Semicolon,
        Separator::Comma,
        Separator::Pipe,
        Separator::Spaces,
    ] {
        let dialect = Dialect {
            separator,
            quote: Quote::Double,
            comment: comment.map(|b| char::from(*b)),
            ..Dialect::default()
        };
        let records = match sample.records(Splitter::new(dialect)?) {
            Ok(records) => records,
            Err(e) => {
                failed.get_or_insert(e);
                continue;
            }
        };
        let width = usual_width(&records).unwrap_or(0);
        let lines = if width > 1 {
            records.iter().filter(|r| r.cells.len() == width).count()
        } else {
            0
        };
        if best.as_ref().is_none_or(|(most, ..)| lines > *most) {
            best = Some((lines, width, dialect, records));
        }
    }
    match (best, failed) {
        (Some((0, _, dialect, records)), _) => {
            let dialect = Dialect { separator: Separator::Comma, ..dialect };
            Ok((dialect, records, "no separator is in every line, so it is one column".into()))
        }
        (Some((lines, width, dialect, records)), _) => Ok((dialect, records, format!("{width} cells in each of {lines} lines"))),
        (None, failed) => Err(failed.unwrap_or(CsvError::Empty)),
    }
}

/// The number of cells most lines have, the greater of two as frequent.
fn usual_width(records: &[Record]) -> Option<usize> {
    let mut counts = BTreeMap::<usize, usize>::new();
    records.iter().for_each(|r| *counts.entry(r.cells.len()).or_default() += 1);
    counts.into_iter().max_by_key(|(width, count)| (*count, *width)).map(|(width, _)| width)
}

fn decimal_of(records: &[&Record], separator: Separator) -> (Decimal, &'static str) {
    if separator == Separator::Comma {
        return (Decimal::Point, "commas stand between the cells");
    }
    let point = Dialect { separator, ..Dialect::default() };
    let comma = Dialect { decimal: Decimal::Comma, ..point };
    let cells = || records.iter().flat_map(|r| &r.cells);
    let with_comma = cells().any(|c| c.contains(',') && number(c, &comma).is_some());
    let with_point = cells().any(|c| c.contains('.') && number(c, &point).is_some());
    match (with_comma, with_point) {
        (true, false) => (Decimal::Comma, "numbers have a comma and none has a point"),
        (true, true) => (Decimal::Point, "numbers with a point and with a comma: a point is more common"),
        (false, _) => (Decimal::Point, "no number has a comma"),
    }
}

/// Whether a line under the head is one of units: short, and most in brackets or without a space.
fn are_units(record: &Record) -> bool {
    record.cells.iter().all(|c| c.chars().count() <= 12 && !c.trim().contains(' '))
}

/// The name and the unit of each of `width` columns: unique, and `column 3` where the file gives none.
fn names_of(head: Option<&Record>, units: Option<&Record>, width: usize) -> impl Iterator<Item = (String, String)> {
    let mut taken = HashSet::new();
    let cell = |record: Option<&Record>, at: usize| record.and_then(|r| r.cells.get(at)).map_or("", |c| c.trim()).to_owned();
    let names: Vec<_> = (0..width)
        .map(|at| {
            let (mut name, mut unit) = named(&cell(head, at));
            if units.is_some() {
                let own = cell(units, at);
                unit = own.trim_matches(['(', ')', '[', ']']).to_owned();
            }
            if name.is_empty() {
                name = format!("column {}", at + 1);
            }
            // room for a number behind it
            while name.len() > NAME_BYTES_MAX - 8 {
                name.pop();
            }
            let free = (1_u32..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") });
            let name = free.into_iter().find(|name| !taken.contains(name)).unwrap_or_default();
            taken.insert(name.clone());
            (name, unit)
        })
        .collect();
    names.into_iter()
}

/// `Vin (V)` and `Vin [V]` as the name and the unit.
fn named(head: &str) -> (String, String) {
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some((name, unit)) = head.strip_suffix(close).and_then(|h| h.rsplit_once(open))
            && !name.trim().is_empty()
        {
            return (name.trim().to_owned(), unit.trim().to_owned());
        }
    }
    (head.to_owned(), String::new())
}

/// What the cells of a column are: numbers or dates where every one is.
fn kind_of<'a, I: Iterator<Item = &'a str>>(cells: impl Fn() -> I, dialect: &Dialect) -> (Kind, String) {
    let count = cells().count();
    if count == 0 {
        return (Kind::Text, "it has no value in the first lines".into());
    }
    if let Some(form) = date_form(cells()) {
        return (Kind::Date(form), format!("all {count} values in the first lines are dates"));
    }
    match cells().find(|c| number(c, dialect).is_none()) {
        None => (Kind::Number, format!("all {count} values in the first lines are numbers")),
        Some(other) => (Kind::Text, format!("{:?} is no number", other.chars().take(20).collect::<String>())),
    }
}

/// The one form in which every cell is a date; the day first where the day never passes 12.
fn date_form<'a>(cells: impl Iterator<Item = &'a str>) -> Option<DateForm> {
    let cells: Vec<_> = cells.collect();
    let all = |form| !cells.is_empty() && cells.iter().all(|c| date(c, form, UtcOffset::new(0)).is_some());
    [DateForm::Iso, DateForm::DayFirst, DateForm::MonthFirst].into_iter().find(|form| all(*form))
}

/// Whether numbers only rise or only fall, two at least.
fn one_way(numbers: impl Iterator<Item = f64>) -> bool {
    let numbers: Vec<_> = numbers.collect();
    numbers.len() > 1 && (numbers.is_sorted_by(|a, b| a < b) || numbers.is_sorted_by(|a, b| a > b))
}

fn role_of(kind: Kind, set: bool) -> (Role, &'static str) {
    match kind {
        Kind::Text => (Role::Label, "text names a row"),
        Kind::Number if set => (Role::Independent, "the first column, and its numbers go one way"),
        Kind::Date(_) => (Role::Measured, "a date is noted, not set"),
        Kind::Number => (Role::Measured, "its numbers follow the others"),
    }
}

/// The column of times, if one has dates, or numbers in a unit of time under a name for it.
fn times_of(columns: &[ColumnChoice]) -> Option<TimeColumn> {
    let is_time = |c: &ColumnChoice| {
        let name = c.name.to_ascii_lowercase();
        let named = ["time", "timestamp", "t", "zeit"].contains(&name.as_str());
        named && c.kind == Kind::Number && ["s", "ms", "µs", "us", "ns"].contains(&c.unit.as_str())
    };
    (0..).zip(columns).find_map(|(at, column)| {
        let why = match column.kind {
            Kind::Date(_) => "the column holds dates".to_owned(),
            _ if is_time(column) => format!("the column is named {:?} and counts {}", column.name, column.unit),
            _ => return None,
        };
        Some(TimeColumn { column: ColumnIndex::new(at), why })
    })
}
