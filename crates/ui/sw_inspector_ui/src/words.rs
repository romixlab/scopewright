//! What a row says: its value with the digits in place, how old it is, and why there is none (TL-382).

use eventfull_view::series::{LaneDigits, ValueRange};
use std::collections::HashMap;
use sw_api::sw_api_types::{SessionTime, TrackRef};
use sw_api::sw_capture_api::{HeldValueOwned, Uncertainty, UncertaintySource, ValueAtOwned, ValueNumberOwned};
use sw_panels::clock;
use sw_reader::Accuracy;
use ww_si::Nanos;

/// What stands for a value that is not there.
pub(crate) const DASH: &str = "–";
/// The word of a value older than its track's pace.
pub(crate) const LATE: &str = "late";
/// How many digits of a number are written.
const DIGITS: u8 = 5;
/// Most rows whose digits are remembered; past it they are found anew.
const ROWS_MAX: usize = 4_096;
/// How far behind the session's time the newest sample of a live device may be before its value is late: samples come in
/// blocks.
const LIVE_SLACK: Nanos<i64> = Nanos::new(500_000_000);

const MICRO: u64 = 1_000;
const MILLI: u64 = 1_000 * MICRO;
const SECOND: u64 = 1_000 * MILLI;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;

/// A row of the list, by the first of its runs.
pub(crate) type Key = TrackRef;

/// The largest number each row showed, which keeps its digits in place while the value moves.
#[derive(Default)]
pub(crate) struct Digits {
    peaks: HashMap<Key, (String, f64)>,
    /// Of the differences.
    apart: HashMap<Key, (String, f64)>,
}

impl Digits {
    /// `number` as the row `key` writes it: five digits of the largest one it showed, in one prefix, with room for the sign.
    pub(crate) fn value(&mut self, key: Key, number: &ValueNumberOwned) -> String {
        written(&mut self.peaks, key, (number.number, number.unit.as_str()))
    }

    /// The difference `by` in `unit`, as the row `key` writes it.
    fn difference(&mut self, key: Key, by: f64, unit: &str) -> String {
        written(&mut self.apart, key, (by, unit))
    }
}

fn written(peaks: &mut HashMap<Key, (String, f64)>, key: Key, (number, unit): (f64, &str)) -> String {
    if peaks.len() >= ROWS_MAX && !peaks.contains_key(&key) {
        peaks.clear();
    }
    let (known, peak) = peaks.entry(key).or_default();
    if known != unit {
        (*known, *peak) = (unit.to_owned(), 0.0);
    }
    if number.is_finite() {
        *peak = peak.max(number.abs());
    }
    LaneDigits::of_range(ValueRange::around(*peak, *peak), DIGITS, unit).value_text(number, unit)
}

/// How far off `number` may be and who says so, a line for its tooltip; empty where nobody does (TL-387).
pub(crate) fn uncertainty(number: &ValueNumberOwned) -> String {
    let Some(Uncertainty { plus_minus, source }) = number.uncertainty else {
        return String::new();
    };
    let declared = match source {
        UncertaintySource::Declared { of_reading, fixed } => Some(Accuracy { of_reading, fixed }),
        UncertaintySource::Averaged => None,
        UncertaintySource::Unknown(_) => return "\nThis build does not know who says how far off it may be.".to_owned(),
    };
    format!("\n{}", sw_reader::uncertainty_words(plus_minus, declared, number.unit.as_str()))
}

/// When a value is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct When {
    pub(crate) at: SessionTime,
    /// The playhead goes with what is recorded.
    pub(crate) is_live: bool,
}

/// What stands under a row's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Note {
    pub(crate) text: String,
    /// The value is older than its track's pace; the text says it in a word.
    pub(crate) is_late: bool,
}

impl Note {
    fn plain(text: String) -> Self {
        Self { text, is_late: false }
    }
}

/// How old `value` is, since when it holds, or why there is none.
pub(crate) fn note(value: &ValueAtOwned, when: When) -> Note {
    match value {
        ValueAtOwned::Held(held) => held_note(held, when),
        ValueAtOwned::BeforeFirst { first } => Note::plain(format!("before its first value, at {}", clock::text(*first))),
        ValueAtOwned::Gap { from, to: Some(to) } => Note::plain(format!("gap from {} to {}", clock::text(*from), clock::text(*to))),
        ValueAtOwned::Gap { from, to: None } => Note::plain(format!("gap since {}", clock::text(*from))),
        ValueAtOwned::Ended { at } => Note::plain(format!("its recording ended at {}", clock::text(*at))),
        ValueAtOwned::Empty => Note::plain("nothing recorded".to_owned()),
        ValueAtOwned::Unreadable => Note::plain("could not be read".to_owned()),
        ValueAtOwned::Unknown(_) => Note::plain("this build does not know what it says".to_owned()),
    }
}

fn held_note(held: &HeldValueOwned, When { at, is_live }: When) -> Note {
    if let Some(end) = held.end.filter(|end| *end < at) {
        return Note::plain(format!("ended {}", ago(end, at)));
    }
    let Some(due) = held.due else {
        return Note::plain(format!("since {}", clock::text(held.since)));
    };
    if at < due {
        // no age: it is as new as the track goes
        return Note::plain(String::new());
    }
    let age = ago(held.since, at);
    let is_late = !is_live || at.raw().saturating_sub(due.raw()) > LIVE_SLACK.get();
    let text = if is_late { format!("{LATE}, {age}") } else { age };
    Note { text, is_late }
}

/// How long before `at` `then` was: `12 ms ago`.
pub(crate) fn ago(then: SessionTime, at: SessionTime) -> String {
    let age = u64::try_from(at.raw().saturating_sub(then.raw())).unwrap_or(0);
    let tenths = |unit: u64| format!("{}.{}", age / unit, age % unit * 10 / unit);
    let span = match age {
        0..MICRO => format!("{age} ns"),
        MICRO..MILLI => format!("{} µs", age / MICRO),
        MILLI..SECOND => format!("{} ms", age / MILLI),
        SECOND..MINUTE => format!("{} s", tenths(SECOND)),
        MINUTE..HOUR => format!("{} min", tenths(MINUTE)),
        HOUR.. => format!("{} h", tenths(HOUR)),
    };
    format!("{span} ago")
}

/// How the value `now` differs from the one at the second mark, `then`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Difference<'v> {
    /// By this much, in the unit of both.
    By(f64, &'v str),
    /// They say the same.
    Same,
    /// They say something else, and are no two numbers of one unit.
    Changed,
    /// One of them is missing.
    Unknown,
}

impl<'v> Difference<'v> {
    pub(crate) fn between(now: &'v ValueAtOwned, then: Option<&ValueAtOwned>) -> Self {
        let (ValueAtOwned::Held(now), Some(ValueAtOwned::Held(then))) = (now, then) else {
            return Self::Unknown;
        };
        match (&now.number, &then.number) {
            (Some(a), Some(b)) if a.unit == b.unit => Self::By(a.number - b.number, a.unit.as_str()),
            _ if now.line == then.line => Self::Same,
            _ => Self::Changed,
        }
    }

    /// It as the row `key` writes it, its digits in place.
    pub(crate) fn text(&self, digits: &mut Digits, key: Key) -> String {
        match self {
            Self::By(by, unit) => digits.difference(key, *by, unit),
            Self::Same => "same".to_owned(),
            Self::Changed => "changed".to_owned(),
            Self::Unknown => DASH.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reads::tests::{at, held};
    use crate::rows::tests::track;
    use ww_api::prelude::MaxLen;

    const MS: i64 = 1_000_000;

    fn volts(number: f64) -> ValueNumberOwned {
        ValueNumberOwned {
            number,
            unit: MaxLen::new("V".to_owned()).expect("short"),
            uncertainty: None,
        }
    }

    #[test]
    fn a_tooltip_names_the_source_of_an_uncertainty_and_makes_none_up() {
        assert_eq!(uncertainty(&volts(1.204)), "");
        let known = |source| ValueNumberOwned {
            uncertainty: Some(Uncertainty { plus_minus: 0.003, source }),
            ..volts(1.204)
        };
        let averaged = uncertainty(&known(UncertaintySource::Averaged));
        assert!(averaged.contains("± 3 mV") && averaged.contains("standard deviation"), "{averaged}");
        let declared = uncertainty(&known(UncertaintySource::Declared { of_reading: 0.001, fixed: 0.002 }));
        assert!(declared.contains("0.1 % of the reading + 2 mV"), "{declared}");
    }

    #[test]
    fn a_number_keeps_its_place_while_it_moves() {
        let mut digits = Digits::default();
        let first = digits.value(track(1, 1), &volts(3.3));
        let widths: Vec<usize> = [3.3, -1.25, 0.004, 0.0].map(|v| digits.value(track(1, 1), &volts(v)).chars().count()).to_vec();
        assert_eq!(widths, vec![first.chars().count(); 4], "as wide with a sign and near zero");
        assert!(!digits.value(track(1, 1), &volts(0.004)).contains('m'), "in one prefix");
    }

    #[test]
    fn an_age_is_told_once_the_next_sample_is_due() {
        let value = ValueAtOwned::Held(held("3.3 V", Some((3.3, "V")), (0, Some(10 * MS))));
        let seen = |ms, is_live| note(&value, When { at: at(ms * MS), is_live });
        assert_eq!(seen(9, false), Note::plain(String::new()));
        assert_eq!(seen(12, false), Note { text: "late, 12 ms ago".to_owned(), is_late: true });
        assert_eq!(seen(12, true), Note::plain("12 ms ago".to_owned()), "a block of samples is on its way");
        assert!(seen(700, true).is_late, "the device went silent");
    }

    #[test]
    fn a_state_says_since_when_and_a_missing_value_why() {
        let when = When { at: at(2_000 * MS), is_live: false };
        let said = |value: ValueAtOwned| note(&value, when).text;
        assert_eq!(said(ValueAtOwned::Held(held("idle", None, (1_500 * MS, None)))), "since 00:00:01.500");
        assert_eq!(said(ValueAtOwned::BeforeFirst { first: at(3_000 * MS) }), "before its first value, at 00:00:03.000");
        assert_eq!(said(ValueAtOwned::Gap { from: at(1_000 * MS), to: None }), "gap since 00:00:01.000");
        assert_eq!(said(ValueAtOwned::Ended { at: at(1_000 * MS) }), "its recording ended at 00:00:01.000");
    }

    #[test]
    fn ages_are_told_in_the_unit_that_suits_them() {
        let told = [999, 12_000, 12 * MS, 3_450 * MS, 90_000 * MS, 5_400_000 * MS].map(|age| ago(at(0), at(age)));
        assert_eq!(told, ["999 ns ago", "12 µs ago", "12 ms ago", "3.4 s ago", "1.5 min ago", "1.5 h ago"]);
    }

    #[test]
    fn two_values_differ_by_a_number_only_in_one_unit() {
        let value = |line: &str, number| ValueAtOwned::Held(held(line, number, (0, None)));
        let now = value("3.5 V", Some((3.5, "V")));
        assert_eq!(Difference::between(&now, Some(&value("3 V", Some((3.0, "V"))))), Difference::By(0.5, "V"));
        assert_eq!(Difference::between(&now, Some(&value("3 A", Some((3.0, "A"))))), Difference::Changed);
        assert_eq!(Difference::between(&value("idle", None), Some(&value("idle", None))), Difference::Same);
        assert_eq!(Difference::between(&now, Some(&ValueAtOwned::Empty)), Difference::Unknown);
    }
}
