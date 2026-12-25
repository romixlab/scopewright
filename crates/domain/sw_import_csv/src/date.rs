//! A cell's text as a moment.

use exact_units::Secs;
use exact_units::origins::UnixNanos;
use jiff::civil::{Date, Time};
use jiff::tz::Offset;

use crate::number::plain;
use crate::{DateForm, Dialect, UtcOffset};

/// The most bytes a date has; a longer text is none.
const DATE_BYTES_MAX: usize = 64;

/// A moment as a cell says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Moment {
    pub(crate) at: UnixNanos<i64>,
    /// Whether the cell names its zone, or counts from a moment that has one
    pub(crate) zoned: bool,
}

/// The moment `text` is written as in `form`, by a clock `ahead` of UTC where it names no zone; None where it is no
/// date, or one more than 292 years from 1970.
pub(crate) fn date(text: &str, form: DateForm, dialect: &Dialect, ahead: Option<UtcOffset>) -> Option<Moment> {
    let text = text.trim();
    if text.len() > DATE_BYTES_MAX {
        return None;
    }
    match form {
        DateForm::UnixSeconds => since_1970(text, dialect, 9),
        DateForm::UnixMillis => since_1970(text, dialect, 6),
        DateForm::Iso | DateForm::DayFirst | DateForm::MonthFirst => on_calendar(text, form, ahead),
    }
}

/// A count since 1970 with `places` digits down to a nanosecond; None where it has more, as they would be lost.
fn since_1970(text: &str, dialect: &Dialect, places: usize) -> Option<Moment> {
    let plain = plain(text, dialect)?;
    let (sign, count) = plain.strip_prefix('-').map_or((1, plain.as_str()), |count| (-1, count));
    let (whole, decimals) = count.split_once('.').unwrap_or((count, "0"));
    let whole: i64 = digits(whole, 1..=18)?;
    let below = decimals_of(decimals, places)?;
    let one = 10_i64.checked_pow(u32::try_from(places).ok()?)?;
    let nanos = whole.checked_mul(one)?.checked_add(below)?.checked_mul(sign)?;
    Some(Moment { at: UnixNanos::from_raw(nanos), zoned: true })
}

fn on_calendar(text: &str, form: DateForm, ahead: Option<UtcOffset>) -> Option<Moment> {
    let (day, time) = text.split_once(['T', ' ']).unwrap_or((text, ""));
    // a browser writes a comma between them
    let day = day_of(day.trim_end_matches(','), form)?;
    let (time, zone) = zone_of(time.trim())?;
    let time = match time {
        "" if zone.is_none() => Time::midnight(),
        time => time_of(time)?,
    };
    let ahead: Secs<i32> = ahead.unwrap_or(UtcOffset::new(0)).convert()?;
    let offset = zone.or_else(|| Offset::from_seconds(ahead.value).ok())?;
    let moment = offset.to_timestamp(day.to_datetime(time)).ok()?;
    let at = i64::try_from(moment.as_nanosecond()).ok().map(UnixNanos::from_raw)?;
    Some(Moment { at, zoned: zone.is_some() })
}

/// A day of the calendar, its year in four digits.
fn day_of(text: &str, form: DateForm) -> Option<Date> {
    let mut parts = text.split(['-', '.', '/']);
    let parts = [parts.next()?, parts.next()?, parts.next().filter(|_| parts.next().is_none())?];
    let [year, month, day] = match (form, parts) {
        (DateForm::DayFirst, [d, m, y]) | (DateForm::MonthFirst, [m, d, y]) => [y, m, d],
        (_, parts) => parts,
    };
    Date::new(digits(year, 4..=4)?, digits(month, 1..=2)?, digits(day, 1..=2)?).ok()
}

/// A time of day without its zone, and the zone behind it; None for a zone that is none.
fn zone_of(text: &str) -> Option<(&str, Option<Offset>)> {
    for utc in ["Z", "z", "UTC", "GMT"] {
        if let Some(time) = text.strip_suffix(utc) {
            return Some((time.trim_end(), Some(Offset::UTC)));
        }
    }
    let Some(at) = text.find(['+', '-']) else {
        return Some((text, None));
    };
    let (time, zone) = text.split_at_checked(at)?;
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let zone = zone.trim_start_matches(['+', '-']);
    let (hours, minutes) = match zone.split_once(':') {
        Some(parts) => parts,
        None if zone.len() > 2 => zone.split_at_checked(2)?,
        None => (zone, "00"),
    };
    let (hours, minutes): (i32, i32) = (digits(hours, 2..=2)?, digits(minutes, 2..=2)?);
    let seconds = (minutes < 60).then_some(sign * (hours * 60 + minutes) * 60)?;
    Some((time.trim_end(), Some(Offset::from_seconds(seconds).ok()?)))
}

/// `14:03`, `9:05:07.25`, `2:03 PM`.
fn time_of(text: &str) -> Option<Time> {
    let lower = text.to_ascii_lowercase();
    let half = [("am", 0), ("a.m.", 0), ("pm", 12), ("p.m.", 12)]
        .into_iter()
        .find_map(|(mark, hours)| Some((lower.strip_suffix(mark)?.trim_end(), hours)));
    let clock = half.map_or(lower.as_str(), |(clock, _)| clock);
    let mut parts = clock.split(':');
    let hour: i8 = digits(parts.next()?, 1..=2)?;
    let minute = digits(parts.next()?, 2..=2)?;
    let (second, decimals) = parts.next().map_or(("00", "0"), |s| s.split_once(['.', ',']).unwrap_or((s, "0")));
    if parts.next().is_some() {
        return None;
    }
    let hour = match half {
        // 12 AM is midnight, 12 PM is noon
        Some((_, hours)) => (1..=12).contains(&hour).then_some(hour % 12 + hours)?,
        None => hour,
    };
    let below = i32::try_from(decimals_of(decimals, 9)?).ok()?;
    Time::new(hour, minute, digits(second, 2..=2)?, below).ok()
}

/// Digits behind a decimal sign as a count of the last of `places`.
fn decimals_of(text: &str, places: usize) -> Option<i64> {
    let count: i64 = digits(text, 1..=places)?;
    let missing = u32::try_from(places.checked_sub(text.len())?).ok()?;
    count.checked_mul(10_i64.checked_pow(missing)?)
}

/// A number of so many digits and nothing else.
fn digits<T: std::str::FromStr>(text: &str, len: std::ops::RangeInclusive<usize>) -> Option<T> {
    let whole = len.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    whole.then(|| text.parse().ok())?
}
