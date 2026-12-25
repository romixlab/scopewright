//! What stands before the decimals and between the thousands.

use super::{Given, Part, Reason};
use crate::number::number;
use crate::split::Record;
use crate::{Decimal, Dialect};

/// What groups digits beside a comma and a point: a space, one that keeps a line together, a thin one, a thin one that
/// keeps a line together, and an apostrophe, typed or typeset.
const GROUPS: [char; 6] = [' ', '\u{a0}', '\u{2009}', '\u{202f}', '\'', '\u{2019}'];
/// The most bytes of a cell that is looked at as a number.
const NUMBER_BYTES_MAX: usize = 64;

/// One way to read numbers.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Reading {
    decimal: Decimal,
    grouping: Option<char>,
}

impl Reading {
    fn in_dialect(self, dialect: Dialect) -> Dialect {
        Dialect { decimal: self.decimal, grouping: self.grouping, ..dialect }
    }

    /// `a decimal comma and a point between thousands`.
    fn text(self) -> String {
        let decimal = if self.decimal == Decimal::Comma {
            "a decimal comma"
        } else {
            "a decimal point"
        };
        let group = match self.grouping {
            None => return decimal.into(),
            Some(',') => "a comma",
            Some('.') => "a point",
            Some('\'' | '\u{2019}') => "an apostrophe",
            Some(_) => "a space",
        };
        format!("{decimal} and {group} between thousands")
    }
}

/// The readings that keep to what was `given`, plain ones first: the first of those that fit most cells is the guess.
fn readings(cells: &[&str], given: &Given) -> Vec<Reading> {
    let mut readings = match given.grouping {
        Part::Guess => all_readings(cells),
        Part::Absent => [Decimal::Point, Decimal::Comma].map(|decimal| Reading { decimal, grouping: None }).into(),
        Part::Is(group) => [Decimal::Point, Decimal::Comma].map(|decimal| Reading { decimal, grouping: Some(group) }).into(),
    };
    readings.retain(|reading| given.decimal.is_none_or(|decimal| decimal == reading.decimal));
    readings
}

fn all_readings(cells: &[&str]) -> Vec<Reading> {
    let (point, comma) = (Decimal::Point, Decimal::Comma);
    let mut readings: Vec<_> = [(point, None), (comma, None), (point, Some(',')), (comma, Some('.'))]
        .map(|(decimal, grouping)| Reading { decimal, grouping })
        .into();
    for group in GROUPS.into_iter().filter(|group| cells.iter().any(|c| c.contains(*group))) {
        readings.extend([point, comma].map(|decimal| Reading { decimal, grouping: Some(group) }));
    }
    readings
}

/// Whether a cell may be a number that is not digits alone.
fn has_mark(cell: &str) -> bool {
    let is_mark = |c: char| matches!(c, '.' | ',') || GROUPS.contains(&c);
    let fits = |c: char| c.is_ascii_digit() || is_mark(c) || matches!(c, '+' | '-' | 'e' | 'E');
    cell.len() <= NUMBER_BYTES_MAX && cell.contains(is_mark) && cell.contains(|c: char| c.is_ascii_digit()) && cell.chars().all(fits)
}

/// `dialect` with the decimal sign and the grouping that most numbers of `table` have, and why. What was `given` stays, and
/// the reason is empty where both were.
pub(super) fn numbers_of(table: &[&Record], dialect: Dialect, given: &Given) -> (Dialect, Reason) {
    if let Some(decimal) = given.decimal
        && !given.grouping.is_guess()
    {
        let grouping = given.grouping.or_guess(|| None);
        return (Reading { decimal, grouping }.in_dialect(dialect), Reason::default());
    }
    let mut cells: Vec<_> = table.iter().flat_map(|r| &r.cells).map(|c| c.trim()).filter(|c| has_mark(c)).collect();
    let readings = readings(&cells, given);
    // what fits no reading is no number: a date, an address
    cells.retain(|cell| readings.iter().any(|reading| number(cell, &reading.in_dialect(dialect)).is_some()));
    let fitting = |reading: Reading| {
        let dialect = reading.in_dialect(dialect);
        cells.iter().filter(|c| number(c, &dialect).is_some()).count()
    };
    let readings: Vec<_> = readings.into_iter().map(|reading| (reading, fitting(reading))).collect();
    let plain = Reading { decimal: Decimal::Point, grouping: None };
    // the plainest one, where what was given fits none: a check of the choices then says why
    let plainest = readings.first().map_or(plain, |(reading, _)| *reading);
    let allowed = readings.iter().filter(|(reading, _)| reading.in_dialect(dialect).check().is_ok());
    // the first of the greatest
    let (best, fits) = allowed
        .copied()
        .reduce(|best, next| if next.1 > best.1 { next } else { best })
        .unwrap_or((plainest, 0));
    let chosen = best.in_dialect(dialect);
    if fits == 0 {
        return (chosen, Reason::likely("no number has a decimal sign or grouped digits"));
    }
    let other = readings
        .iter()
        .filter(|(reading, count)| *reading != best && *count >= fits)
        .find_map(|(reading, _)| {
            let other = reading.in_dialect(dialect);
            cells.iter().find_map(|cell| match (number(cell, &chosen), number(cell, &other)) {
                (this, Some(that)) if this != Some(that) => Some(format!("{cell:?} is {that} with {}", reading.text())),
                _ => None,
            })
        });
    let text = format!("{fits} of {} numbers with a mark have {}", cells.len(), best.text());
    let reason = match other {
        // three decimals are more common than thousands without decimals
        Some(other) if best == plain => Reason::likely(text).or(Some(other)),
        Some(other) => Reason::open(text, other),
        None if fits == cells.len() => Reason::sure(text),
        None => Reason::likely(text),
    };
    (chosen, reason)
}
