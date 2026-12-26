//! What stands between and around the cells.

use std::collections::BTreeMap;

use super::{Given, Reason, Sample, Sampled};
use crate::encoding::{Decoder, Piece};
use crate::split::{Quoting, Record};
use crate::{CsvError, Dialect, Encoding, Quote, Separator};

/// Earlier ones win a tie: a comma comes after those that decimal commas may stand beside.
const SEPARATORS: [Separator; 5] = [
    Separator::Tab,
    Separator::Semicolon,
    Separator::Comma,
    Separator::Pipe,
    Separator::Spaces,
];

/// The rows of a sample, and why they are split so.
pub(super) struct Split {
    pub(super) dialect: Dialect,
    pub(super) records: Vec<Record>,
    /// The number of cells most of them have
    pub(super) width: usize,
    pub(super) separator: Reason,
    pub(super) quote: Reason,
}

/// A sample split in one way.
struct Tried {
    dialect: Dialect,
    records: Vec<Record>,
    quoting: Quoting,
    width: usize,
    /// How many rows have that many cells, where it is more than one
    lines: usize,
}

impl Tried {
    fn new(sample: Sample<'_>, dialect: Dialect) -> Result<Self, CsvError> {
        let Sampled { records, quoting, .. } = sample.split(dialect)?;
        let width = usual_width(&records);
        let lines = if width > 1 {
            records.iter().filter(|r| r.cells.len() == width).count()
        } else {
            0
        };
        Ok(Self { dialect, records, quoting, width, lines })
    }

    /// `3 cells in each of 4 lines`.
    fn text(&self) -> String {
        let (width, lines, all) = (self.width, self.lines, self.records.len());
        if lines == all {
            format!("{width} cells in each of {lines} lines")
        } else {
            format!("{width} cells in {lines} of {all} lines")
        }
    }
}

/// Splits `sample` in the way that fits most of its lines and keeps to what was `given`.
pub(super) fn split_of(sample: Sample<'_>, encoding: Encoding, given: &Given) -> Result<Split, CsvError> {
    let dialect = Dialect {
        encoding,
        comment: given.comment.or_guess(|| first_char(sample, encoding).filter(|c| matches!(c, '#' | '%'))),
        decimal: given.likely_decimal(),
        grouping: given.grouping.or_guess(|| None),
        ..Dialect::default()
    };
    let ((tried, separator), quote) = match given.quote {
        Some(quote) => (best_of(sample, Dialect { quote, ..dialect }, given.separator)?, Reason::default()),
        None => quoted(sample, dialect, given.separator)?,
    };
    if tried.records.is_empty() {
        return Err(if sample.whole { CsvError::Empty } else { CsvError::SampleShort });
    }
    let Tried { dialect, records, width, .. } = tried;
    Ok(Split { dialect, records, width, separator, quote })
}

/// A way to split, and why its separator is the one.
type Best = (Tried, Reason);

/// The better of cells between double quotes and between apostrophes, and why.
fn quoted(sample: Sample<'_>, dialect: Dialect, separator: Option<Separator>) -> Result<(Best, Reason), CsvError> {
    let double = best_of(sample, dialect, separator);
    // a word may begin with an apostrophe, so it is a quote only where each that opens a cell also closes it
    let single = best_of(sample, Dialect { quote: Quote::Single, ..dialect }, separator).ok();
    let single = single.filter(|(tried, _)| tried.quoting.closed > 0 && tried.quoting.broken == 0);
    Ok(match (double, single) {
        (Ok(double), Some(_)) if double.0.quoting.closed > 0 => {
            let reason = Reason::open("cells stand between double quotes", "cells stand between apostrophes");
            (double, reason)
        }
        (_, Some(single)) => {
            let closed = single.0.quoting.closed;
            (
                single,
                Reason::likely(format!("{closed} cells stand between apostrophes and none between double quotes")),
            )
        }
        (double, None) => {
            let double = double?;
            let reason = match double.0.quoting.closed {
                0 => Reason::likely("no cell stands between quotes"),
                closed => Reason::sure(format!("{closed} cells stand between double quotes")),
            };
            (double, reason)
        }
    })
}

/// The separators that stand for nothing else in `dialect`; all where it contradicts itself, which a check then says.
fn separators(dialect: Dialect) -> Vec<Separator> {
    let fits = |separator: &Separator| Dialect { separator: *separator, ..dialect }.check().is_ok();
    let fitting: Vec<_> = SEPARATORS.into_iter().filter(fits).collect();
    if fitting.is_empty() { SEPARATORS.into() } else { fitting }
}

/// The separator that gives the most lines of one width, and why; the one `given`, without a reason, where there is one.
fn best_of(sample: Sample<'_>, dialect: Dialect, given: Option<Separator>) -> Result<Best, CsvError> {
    if let Some(separator) = given {
        return Ok((Tried::new(sample, Dialect { separator, ..dialect })?, Reason::default()));
    }
    let separators = separators(dialect);
    let (best, other) = widest(sample, dialect, &separators)?;
    if best.lines == 0 {
        return one_column(sample, best.dialect, &separators);
    }
    let sure = best.lines == best.records.len() && other.is_none();
    let reason = if sure {
        Reason::sure(best.text())
    } else {
        Reason::likely(best.text()).or(other)
    };
    Ok((best, reason))
}

/// The first of the ways with the most lines of one width, and what another gives that has as many.
fn widest(sample: Sample<'_>, dialect: Dialect, separators: &[Separator]) -> Result<(Tried, Option<String>), CsvError> {
    let mut best: Option<Tried> = None;
    let mut other = None;
    let mut failed = None;
    for separator in separators.iter().copied() {
        match Tried::new(sample, Dialect { separator, ..dialect }) {
            Err(e) => {
                failed.get_or_insert(e);
            }
            Ok(tried) => match &best {
                Some(best) if tried.lines <= best.lines => other = other.or_else(|| tied(&tried, best)),
                _ => {
                    other = None;
                    best = Some(tried);
                }
            },
        }
    }
    let best = best.ok_or(failed.unwrap_or(CsvError::Empty))?;
    Ok((best, other))
}

/// Read again where no separator is in every line, as a comma may stand in some lines.
fn one_column(sample: Sample<'_>, dialect: Dialect, separators: &[Separator]) -> Result<Best, CsvError> {
    let separator = if separators.contains(&Separator::Comma) {
        Separator::Comma
    } else {
        dialect.separator
    };
    let tried = Tried::new(sample, Dialect { separator, ..dialect })?;
    Ok((tried, Reason::likely("no separator is in every line, so it is one column")))
}

/// What `tried` gives where it fits as many lines as `best`. Spaces inside of texts and dates are no other reading.
fn tied(tried: &Tried, best: &Tried) -> Option<String> {
    let separator = tried.dialect.separator;
    let ties = tried.lines > 0 && tried.lines == best.lines && separator != Separator::Spaces;
    ties.then(|| format!("{} between the cells, {}", name(separator), tried.text()))
}

fn name(separator: Separator) -> &'static str {
    match separator {
        Separator::Comma => "a comma",
        Separator::Semicolon => "a semicolon",
        Separator::Tab => "a tab",
        Separator::Pipe => "a vertical bar",
        Separator::Spaces => "spaces",
    }
}

/// The number of cells most lines have, the greater of two as frequent; 0 without a line.
fn usual_width(records: &[Record]) -> usize {
    let mut counts = BTreeMap::<usize, usize>::new();
    for record in records {
        *counts.entry(record.cells.len()).or_default() += 1;
    }
    counts.into_iter().max_by_key(|(width, count)| (*count, *width)).map_or(0, |(width, _)| width)
}

/// The first character that is no space or line end.
fn first_char(sample: Sample<'_>, encoding: Encoding) -> Option<char> {
    let mut decoder = Decoder::new(encoding);
    let pieces = sample.bytes.iter().flat_map(|byte| decoder.push(*byte)).flatten();
    pieces
        .filter_map(|piece| if let Piece::Char(c) = piece { Some(c) } else { None })
        .find(|c| !c.is_whitespace())
}
