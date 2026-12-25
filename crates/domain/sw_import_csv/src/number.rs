//! A cell's text as a number or a date.

use exact_units::Secs;
use exact_units::origins::UnixNanos;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::Offset;

use crate::{DateForm, Decimal, Dialect, UtcOffset};

/// What stands for no value in a column of numbers or dates, in any case of its letters.
const MISSING: [&str; 6] = ["", "-", "nan", "na", "n/a", "null"];

/// Whether `text` says that there is no value.
pub(crate) fn is_missing(text: &str) -> bool {
    let text = text.trim();
    MISSING.iter().any(|word| text.eq_ignore_ascii_case(word))
}

/// The number `text` is written as; None where it is none.
pub(crate) fn number(text: &str, dialect: &Dialect) -> Option<f64> {
    let mark = if dialect.decimal == Decimal::Comma { ',' } else { '.' };
    let mut plain = String::with_capacity(text.len());
    for c in text.trim().chars() {
        match c {
            c if c == mark => plain.push('.'),
            c if Some(c) == dialect.grouping => {}
            '0'..='9' | '+' | '-' | 'e' | 'E' => plain.push(c),
            // also "inf", which a float reads as well
            c if c.is_ascii_alphabetic() => plain.push(c),
            _ => return None,
        }
    }
    plain.parse().ok()
}

/// The moment `text` is written as in `form`, by a clock `ahead` of UTC where it names none; None where it is no date,
/// or one more than 292 years from 1970.
pub(crate) fn date(text: &str, form: DateForm, ahead: UtcOffset) -> Option<UnixNanos<i64>> {
    let (day, time) = text.trim().split_once(['T', ' ']).unwrap_or((text.trim(), ""));
    let (day, time) = (day_of(day, form)?, time.trim());
    let moment = if time.ends_with(['Z', 'z']) || time.contains(['+', '-']) {
        // the zone it names holds, with or without a space before it
        let time: String = time.split(' ').collect();
        format!("{day}T{time}").parse::<Timestamp>().ok()?
    } else {
        let time = if time.is_empty() { Time::midnight() } else { time.parse().ok()? };
        let ahead: Secs<i32> = ahead.convert()?;
        Offset::from_seconds(ahead.value).ok()?.to_timestamp(day.to_datetime(time)).ok()?
    };
    i64::try_from(moment.as_nanosecond()).ok().map(UnixNanos::from_raw)
}

/// A day of the calendar, its year in four digits.
fn day_of(text: &str, form: DateForm) -> Option<Date> {
    let parts: Vec<_> = text.split(['-', '.', '/']).collect();
    let (year, month, day) = match (form, parts.as_slice()) {
        (DateForm::Iso, [y, m, d]) | (DateForm::DayFirst, [d, m, y]) | (DateForm::MonthFirst, [m, d, y]) => (y, m, d),
        _ => return None,
    };
    let whole = year.len() == 4;
    whole.then(|| Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok())?
}
