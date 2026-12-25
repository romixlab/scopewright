//! What each column holds, and what it is to the others.

use std::collections::HashMap;

use super::dates::{counted, dates_of};
use super::names::Named;
use super::{ColumnWhy, Reason, TimeColumn};
use crate::number::{is_missing, number};
use crate::read::ColumnIndex;
use crate::split::Record;
use crate::{ColumnChoice, Dialect, Kind, Role};

/// What the name of a column of errors has before or behind the name of its values, in small letters.
const ERROR_WORDS: [&str; 14] = [
    "standard deviation",
    "std dev",
    "uncertainty",
    "stddev",
    "stdev",
    "error",
    "fehler",
    "sigma",
    "err",
    "unc",
    "std",
    "+/-",
    "±",
    "σ",
];

/// What the numbers of a column have in common.
#[derive(Clone, Copy, Default)]
struct Course {
    /// They only rise or only fall, two at least
    one_way: bool,
    negative: bool,
}

pub(super) fn columns_of(names: &[Named], rows: &[&Record], dialect: &Dialect) -> (Vec<ColumnChoice>, Vec<ColumnWhy>) {
    let looked: Vec<_> = (0..)
        .zip(names)
        .map(|(at, named)| {
            let cells = || rows.iter().filter_map(move |r| r.cells.get(at)).map(String::as_str).filter(|c| !is_missing(c));
            let (kind, why) = kind_of(cells, named, dialect);
            let course = if kind == Kind::Number {
                course(cells().filter_map(|c| number(c, dialect)))
            } else {
                Course::default()
            };
            (kind, why, course)
        })
        .collect();
    let kinds: Vec<_> = looked.iter().map(|(kind, ..)| *kind).collect();
    let values = Values::new(names, &kinds);
    let columns = (0..).zip(names).zip(looked).map(|((at, named), (kind, kind_why, course))| {
        let error = (kind == Kind::Number).then(|| values.error_of(at, named, course.negative)).flatten();
        let (role, role_why) = error.unwrap_or_else(|| role_of(kind, at == 0 && course.one_way));
        let choice = ColumnChoice {
            name: named.name.clone(),
            unit: named.unit.clone(),
            kind,
            role,
            kept: true,
        };
        (choice, ColumnWhy { kind: kind_why, role: role_why })
    });
    columns.unzip()
}

/// What the cells of a column are: numbers or dates where every one is.
fn kind_of<'a, I: Iterator<Item = &'a str>>(cells: impl Fn() -> I, named: &Named, dialect: &Dialect) -> (Kind, Reason) {
    let count = cells().count();
    if count == 0 {
        return (Kind::Text, Reason::likely("it has no value in the first lines"));
    }
    if let Some(dates) = dates_of(&cells, dialect) {
        return dates;
    }
    let others = cells().filter(|c| number(c, dialect).is_none()).count();
    let Some(other) = cells().find(|c| number(c, dialect).is_none()) else {
        let numbers = || (Kind::Number, Reason::sure(format!("all {count} values in the first lines are numbers")));
        return counted(&cells, named, dialect).unwrap_or_else(numbers);
    };
    let reason = Reason::likely(format!("{:?} is no number", other.chars().take(20).collect::<String>()));
    let mostly = (others * 2 <= count).then(|| format!("numbers, with {others} of {count} values refused"));
    (Kind::Text, reason.or(mostly))
}

fn course(numbers: impl Iterator<Item = f64>) -> Course {
    let numbers: Vec<_> = numbers.collect();
    let one_way = numbers.len() > 1 && (numbers.is_sorted_by(|a, b| a < b) || numbers.is_sorted_by(|a, b| a > b));
    Course { one_way, negative: numbers.iter().any(|n| *n < 0.0) }
}

fn role_of(kind: Kind, set: bool) -> (Role, Reason) {
    let (role, why) = match kind {
        Kind::Text => (Role::Label, "text names a row"),
        Kind::Number if set => (Role::Independent, "the first column, and its numbers go one way"),
        Kind::Date(_) => (Role::Measured, "a date is noted, not set"),
        Kind::Number => (Role::Measured, "its numbers follow the others"),
    };
    (role, Reason::likely(why))
}

/// The columns that an error may belong to.
struct Values<'a> {
    names: &'a [Named],
    /// Whether a column has numbers that are no errors themselves
    are: Vec<bool>,
    /// The places of those by their name in small letters, from the left
    places: HashMap<String, Vec<usize>>,
}

impl<'a> Values<'a> {
    fn new(names: &'a [Named], kinds: &[Kind]) -> Self {
        let mut places = HashMap::<_, Vec<usize>>::new();
        let mut are = Vec::with_capacity(names.len());
        for (at, (named, kind)) in names.iter().zip(kinds).enumerate() {
            let is = *kind == Kind::Number && error_base(&named.head).is_none();
            are.push(is);
            if is {
                places.entry(trimmed(&named.head.to_lowercase()).to_owned()).or_default().push(at);
            }
        }
        Self { names, are, places }
    }

    /// The role of the numbers `named` at `at` where their name is one of errors; None where it is not.
    fn error_of(&self, at: usize, named: &Named, negative: bool) -> Option<(Role, Reason)> {
        let base = error_base(&named.head)?;
        let measured = |why: String| Some((Role::Measured, Reason::likely(why)));
        let of = if base.is_empty() {
            at.checked_sub(1).filter(|left| self.are.get(*left) == Some(&true))
        } else {
            // of several with this name, the nearest at the left
            let places = self.places.get(&base)?;
            places.get(places.partition_point(|place| *place < at).saturating_sub(1)).copied()
        };
        let Some(of) = of.and_then(|of| self.names.get(of)) else {
            return measured("it is named as an error, but no column of numbers stands at its left".into());
        };
        if negative {
            return measured(format!("it is named as an error of {:?}, but has numbers below zero", of.name));
        }
        if !named.unit.is_empty() && named.unit != of.unit {
            return measured(format!("it is named as an error of {:?}, but has another unit", of.name));
        }
        let reason = if base.is_empty() {
            Reason::likely(format!("it is named {:?} and stands beside {:?}", named.head, of.name)).or(Some("measured by itself".into()))
        } else {
            Reason::likely(format!("its name is that of {:?} with a word for an error", of.name))
        };
        Some((Role::ErrorOf(of.name.clone()), reason))
    }
}

/// What is left of a name without its word for an error, in small letters: `vout` of `Vout_err`; None without one.
fn error_base(name: &str) -> Option<String> {
    let name = name.to_lowercase();
    // a word ends where no letter or digit goes on; a sign always does
    let apart =
        |word: &str, next: Option<char>| !word.starts_with(|c: char| c.is_ascii_alphabetic()) || !next.is_some_and(char::is_alphanumeric);
    ERROR_WORDS.into_iter().find_map(|word| {
        let before = name.strip_suffix(word).filter(|rest| apart(word, rest.chars().next_back()));
        let behind = || name.strip_prefix(word).filter(|rest| apart(word, rest.chars().next()));
        let rest = trimmed(before.or_else(behind)?);
        Some(trimmed(rest.strip_prefix("of ").unwrap_or(rest)).to_owned())
    })
}

/// A name without what joins it to a word.
fn trimmed(name: &str) -> &str {
    name.trim_matches([' ', '_', '-', '.', ':'])
}

/// The column of times, if one has dates, or numbers in a unit of time under a name for it.
pub(super) fn times_of(columns: &[ColumnChoice]) -> Option<TimeColumn> {
    let is_time = |c: &ColumnChoice| {
        let name = c.name.to_ascii_lowercase();
        let named = ["time", "timestamp", "t", "zeit"].contains(&name.as_str());
        named && c.kind == Kind::Number && ["s", "ms", "µs", "us", "ns"].contains(&c.unit.as_str())
    };
    (0..).zip(columns).find_map(|(at, column)| {
        let why = match column.kind {
            Kind::Date(_) => Reason::sure("the column holds dates"),
            _ if is_time(column) => Reason::likely(format!("the column is named {:?} and counts {}", column.name, column.unit)),
            _ => return None,
        };
        Some(TimeColumn { column: ColumnIndex::new(at), why })
    })
}
