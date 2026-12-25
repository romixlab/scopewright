//! What a file looks like, with the reason of each guess.

mod columns;
mod dates;
mod encoding;
mod names;
mod numbers;
mod reason;
mod split;

pub use reason::{Reason, Sureness};

use crate::number::number;
use crate::read::ColumnIndex;
use crate::split::{Quoting, Record, Splitter, line_after};
use crate::{Choices, CsvError, Dialect, Layout, LineNumber};
use columns::{columns_of, times_of};
use dates::is_date;
use encoding::encoding_of;
use exact_units::Bytes;
use names::{are_units, names_of};
use numbers::numbers_of;
use split::{Split, split_of};
use std::collections::BTreeMap;

/// The most bytes of a file a guess and a preview look at: 1 MiB. What is behind them in a [Sample] is not read.
pub const SAMPLE_BYTES_MAX: usize = 1 << 20;

/// The first bytes of a file. 64 KiB show enough of most.
#[derive(Debug, Clone, Copy)]
pub struct Sample<'a> {
    /// The bytes, from the file's first.
    pub bytes: &'a [u8],
    /// Whether they are the whole file: else its last line may be cut off, and is left out.
    pub whole: bool,
}

/// What a sample is under one dialect.
pub(crate) struct Sampled {
    /// Its rows, comments and empty lines left out.
    pub(crate) records: Vec<Record>,
    pub(crate) quoting: Quoting,
    pub(crate) not_text: Bytes<u64>,
}

impl Sample<'_> {
    /// Not more of it than is looked at.
    fn clipped(self) -> Self {
        match self.bytes.get(..SAMPLE_BYTES_MAX) {
            Some(bytes) if bytes.len() < self.bytes.len() => Self { bytes, whole: false },
            _ => self,
        }
    }

    pub(crate) fn split(self, dialect: Dialect) -> Result<Sampled, CsvError> {
        let sample = self.clipped();
        let mut records = Vec::new();
        let mut splitter = Splitter::new(dialect);
        splitter.push(sample.bytes, |record| records.push(record))?;
        if sample.whole {
            records.extend(splitter.finish()?);
        }
        Ok(Sampled {
            records,
            quoting: splitter.quoting(),
            not_text: splitter.unfit().bytes,
        })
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
    pub why: Reason,
}

/// Why the choices are what they are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Why {
    /// The encoding.
    pub encoding: Reason,
    /// The separator.
    pub separator: Reason,
    /// The quote.
    pub quote: Reason,
    /// The decimal sign, and what groups digits.
    pub decimal: Reason,
    /// The head, or that there is none.
    pub head: Reason,
    /// Where the units come from.
    pub units: Reason,
    /// The reasons per column of the file.
    pub columns: Vec<ColumnWhy>,
}

/// Why a column is what it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnWhy {
    /// What its cells are.
    pub kind: Reason,
    /// What it is to the others.
    pub role: Reason,
}

/// Looks at the first bytes of a file.
///
/// An error for a file without values, for one that is no text, and where the first row is longer than the sample.
/// Every other text is a table of some kind, if only of one column of text.
pub fn guess(sample: Sample<'_>) -> Result<Guessed, CsvError> {
    let sample = sample.clipped();
    let (encoding, encoding_why) = encoding_of(sample)?;
    let Split { dialect, records, width, separator, quote } = split_of(sample, encoding)?;
    // what stands above the first line of the usual width is no part of the table
    let table: Vec<&Record> = records.iter().skip_while(|r| r.cells.len() != width).collect();
    let (dialect, decimal) = numbers_of(&table, dialect);
    let Parts { head, units, rows } = parts_of(&table, &dialect);
    let above = units.or(head).map(|r| r.line.get());
    let first = rows.first().map_or_else(|| line_after(above.unwrap_or(0)), |r| r.line);
    let names = names_of(head, units, width);
    let (columns, columns_why) = columns_of(&names, rows, &dialect);
    let why = Why {
        encoding: encoding_why,
        separator,
        quote,
        decimal,
        head: match head {
            Some(head) => Reason::likely(format!("line {} has no number", head.line.get())),
            None => Reason::likely("the first line has values, or no line has a number"),
        },
        units: match units {
            Some(units) => Reason::likely(format!("line {} has units alone", units.line.get())),
            None => Reason::likely("in brackets behind the names"),
        },
        columns: columns_why,
    };
    let times = times_of(&columns);
    let layout = Layout { head: head.map(|r| r.line), units: units.map(|r| r.line), first };
    let choices = Choices { dialect, layout, columns, utc_offset: None };
    Ok(Guessed { choices, why, times })
}

/// Guesses the columns alone, where a person or a script has said how the text is cut and where its rows begin: a
/// corrected separator gives other columns than the first [guess].
///
/// [Why] has reasons for the columns; those of the other choices are empty, as nobody guessed them. An error where the
/// sample can't be read so, where no line is left to read, and where the choices contradict each other
/// ([Choices::check]). [CsvError::SampleShort] where the file goes on and the sample ends before its first row does.
pub fn guess_columns(sample: Sample<'_>, dialect: Dialect, layout: Layout) -> Result<Guessed, CsvError> {
    let Sampled { records, .. } = sample.split(dialect)?;
    let rows: Vec<&Record> = records.iter().filter(|r| r.line.get() >= layout.first.get()).collect();
    let at = |line: Option<LineNumber>| line.and_then(|line| records.iter().find(|r| r.line == line));
    let (head, units) = (at(layout.head), at(layout.units));
    let mut widths = BTreeMap::new();
    for row in &rows {
        *widths.entry(row.cells.len()).or_insert(0_usize) += 1;
    }
    let usual = widths.into_iter().max_by_key(|&(width, rows)| (rows, width)).map(|(width, _)| width);
    if rows.is_empty() && !sample.whole {
        return Err(CsvError::SampleShort);
    }
    let width = usual.max(head.map(|r| r.cells.len())).ok_or_else(|| {
        let first = layout.first.get();
        CsvError::Choices(format!("nothing is left to read from line {first} on"))
    })?;
    let (columns, columns_why) = columns_of(&names_of(head, units, width), &rows, &dialect);
    let choices = Choices { dialect, layout, columns, utc_offset: None };
    choices.check()?;
    let times = times_of(&choices.columns);
    Ok(Guessed {
        choices,
        why: Why { columns: columns_why, ..Why::default() },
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
    let is_value = |text: &String| number(text, dialect).is_some() || is_date(text, dialect);
    let has_values = |record: &Record| record.cells.iter().any(is_value);
    let words = |record: &&&Record| !has_values(record) && record.cells.iter().any(|c| !c.is_empty());
    let any = table.iter().any(|record| has_values(record));
    let head = table.first().filter(|_| any).filter(words).copied();
    let units = head.and_then(|_| table.get(1)).filter(words).filter(|r| are_units(r)).copied();
    let rows = table.get(usize::from(head.is_some()) + usize::from(units.is_some())..).unwrap_or_default();
    Parts { head, units, rows }
}
