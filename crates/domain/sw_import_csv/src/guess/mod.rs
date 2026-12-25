//! What a file looks like, with the reason of each guess.

mod columns;
mod dates;
mod encoding;
mod given;
mod names;
mod numbers;
mod reason;
mod split;

pub use given::{Given, Part};
pub use reason::{Reason, Sureness};

use crate::number::number;
use crate::read::ColumnIndex;
use crate::split::{Quoting, Record, Splitter, line_after};
use crate::{Choices, ColumnChoice, CsvError, Dialect, Layout, LineNumber};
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

/// The most line ends of a sample that [Sample::first_lines] keeps. A guess holds every row several times over, and a row of
/// one digit takes a hundred times its bytes, so 1 MiB of them would take more memory than a confined process has.
pub const SAMPLE_LINES_MAX: usize = 1 << 16;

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
    /// The sample up to its line end number [SAMPLE_LINES_MAX].
    #[must_use]
    pub fn first_lines(self) -> Self {
        // each line has one of these bytes at its end, in every encoding
        let mut ends = (1_usize..).zip(self.bytes).filter(|(_, byte)| matches!(**byte, b'\n' | b'\r'));
        let Some((behind, _)) = ends.nth(SAMPLE_LINES_MAX - 1) else {
            return self;
        };
        // a character of UTF-16 stays whole
        match self.bytes.get(..behind.next_multiple_of(2)) {
            Some(bytes) if bytes.len() < self.bytes.len() => Self { bytes, whole: false },
            _ => self,
        }
    }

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
    guess_with(sample, &Given::default())
}

/// Looks at the first bytes of a file with some choices already made, and guesses the others beside them.
///
/// [Why] has a reason for each choice that was guessed; the reason of one that was given is empty. The errors are those of
/// [guess], and [CsvError::Choices] where the lines given leave nothing to read. Choices given may contradict each other:
/// ask [Choices::check] or [Choices::contradiction] before you read with them.
pub fn guess_with(sample: Sample<'_>, given: &Given) -> Result<Guessed, CsvError> {
    let sample = sample.clipped();
    let (encoding, encoding_why) = match given.encoding {
        Some(encoding) => (encoding, Reason::default()),
        None => encoding_of(sample)?,
    };
    let Split { dialect, records, width, separator, quote } = split_of(sample, encoding, given)?;
    // what stands above the first line of the usual width is no part of the table
    let table: Vec<&Record> = records.iter().skip_while(|r| r.cells.len() != width).collect();
    let (dialect, decimal) = numbers_of(&table, dialect, given);
    let layout = layout_of(&records, &table, &dialect, given);
    let width = given.has_no_layout().then_some(width);
    let (columns, columns_why) = columns_under(sample, &records, (&dialect, layout), width)?;
    let (head, units) = whys_of(layout, given);
    let why = Why {
        encoding: encoding_why,
        separator,
        quote,
        decimal,
        head,
        units,
        columns: columns_why,
    };
    let times = times_of(&columns);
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
    let (columns, columns_why) = columns_under(sample, &records, (&dialect, layout), None)?;
    let choices = Choices { dialect, layout, columns, utc_offset: None };
    choices.check()?;
    let times = times_of(&choices.columns);
    Ok(Guessed {
        choices,
        why: Why { columns: columns_why, ..Why::default() },
        times,
    })
}

/// The columns of `records` read so. Without a `width`, as many as most rows have, or more where the head has more.
fn columns_under(
    sample: Sample<'_>,
    records: &[Record],
    (dialect, layout): (&Dialect, Layout),
    width: Option<usize>,
) -> Result<(Vec<ColumnChoice>, Vec<ColumnWhy>), CsvError> {
    let rows: Vec<&Record> = records.iter().filter(|r| r.line.get() >= layout.first.get()).collect();
    let at = |line: Option<LineNumber>| line.and_then(|line| records.iter().find(|r| r.line == line));
    let (head, units) = (at(layout.head), at(layout.units));
    let width = match width {
        Some(width) => width,
        None => width_of(sample, &rows, (head, layout.first))?,
    };
    Ok(columns_of(&names_of(head, units, width), &rows, dialect))
}

/// How many columns `rows` have under `head`. An error where there is neither.
fn width_of(sample: Sample<'_>, rows: &[&Record], (head, first): (Option<&Record>, LineNumber)) -> Result<usize, CsvError> {
    let mut widths = BTreeMap::new();
    for row in rows {
        *widths.entry(row.cells.len()).or_insert(0_usize) += 1;
    }
    let usual = widths.into_iter().max_by_key(|&(width, rows)| (rows, width)).map(|(width, _)| width);
    if rows.is_empty() && !sample.whole {
        return Err(CsvError::SampleShort);
    }
    usual
        .max(head.map(|r| r.cells.len()))
        .ok_or_else(|| CsvError::Choices(format!("nothing is left to read from line {} on", first.get())))
}

/// Where the parts of the file are. The head is a first line of `table` without a value above some with one, and a line
/// of units stands right under it. The rows begin behind both.
fn layout_of(records: &[Record], table: &[&Record], dialect: &Dialect, given: &Given) -> Layout {
    let is_value = |text: &String| number(text, dialect).is_some() || is_date(text, dialect);
    let has_values = |record: &Record| record.cells.iter().any(is_value);
    let has_words = |record: &&Record| !has_values(record) && record.cells.iter().any(|c| !c.is_empty());
    let is_above = |line: LineNumber, other: Option<LineNumber>| other.is_none_or(|other| line.get() < other.get());
    let behind = |line: u64| records.iter().find(|r| r.line.get() > line);

    let units_given = if let Part::Is(line) = given.units { Some(line) } else { None };
    let head = given.head.or_guess(|| {
        let any = table.iter().any(|record| has_values(record));
        let head = table.first().copied().filter(|_| any).filter(has_words)?.line;
        (is_above(head, units_given) && is_above(head, given.first)).then_some(head)
    });
    let units = given.units.or_guess(|| {
        let units = behind(head?.get()).filter(has_words).filter(|r| are_units(r))?.line;
        is_above(units, given.first).then_some(units)
    });
    let first = given.first.unwrap_or_else(|| {
        let above = head.into_iter().chain(units).map(LineNumber::get).max();
        let row = above.map_or_else(|| table.first().copied(), behind);
        row.map_or_else(|| line_after(above.unwrap_or(0)), |r| r.line)
    });
    Layout { head, units, first }
}

/// Why the head and the units are where they are, each empty where it was given.
fn whys_of(layout: Layout, given: &Given) -> (Reason, Reason) {
    let head = match layout.head {
        _ if !given.head.is_guess() => Reason::default(),
        Some(head) => Reason::likely(format!("line {} has no number", head.get())),
        None => Reason::likely("the first line has values, or no line has a number"),
    };
    let units = match layout.units {
        _ if !given.units.is_guess() => Reason::default(),
        Some(units) => Reason::likely(format!("line {} has units alone", units.get())),
        None => Reason::likely("in brackets behind the names"),
    };
    (head, units)
}
