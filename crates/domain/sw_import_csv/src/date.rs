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
    let at = UnixNanos::from_raw(whole.checked_mul(one)?.checked_add(below)?.checked_mul(sign)?);
    Some(Moment { at, zoned: true })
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
    Some((time.trim_end(), Some(offset_of(zone)?)))
}

/// `+01:00`, `-0530` or `+01` as an offset from UTC.
fn offset_of(zone: &str) -> Option<Offset> {
    let clock = zone.get(1..)?;
    let (hour, minute) = match clock.split_once(':') {
        Some(parts) => parts,
        None if clock.len() == 2 => (clock, "00"),
        None => clock.split_at_checked(2)?,
    };
    // how far a clock is ahead reads as the time it shows at midnight in UTC
    let shown = Time::new(digits(hour, 2..=2)?, digits(minute, 2..=2)?, 0, 0).ok()?;
    let ahead = i32::try_from(shown.duration_since(Time::midnight()).as_secs()).ok()?;
    Offset::from_seconds(if zone.starts_with('-') { -ahead } else { ahead }).ok()
}

/// `14:03`, `9:05:07.25`, `2:03 PM`.
fn time_of(text: &str) -> Option<Time> {
    let lower = text.to_ascii_lowercase();
    let (clock, half) = half_of(&lower);
    let (hour, rest) = clock.split_once(':')?;
    let (minute, second) = rest.split_once(':').unwrap_or((rest, "00"));
    let (second, decimals) = second.split_once(['.', ',']).unwrap_or((second, "0"));
    let hour = hour_of(digits(hour, 1..=2)?, half)?;
    let below = i32::try_from(decimals_of(decimals, 9)?).ok()?;
    Time::new(hour, digits(minute, 2..=2)?, digits(second, 2..=2)?, below).ok()
}

/// The half of the day a clock of twelve hours names.
#[derive(Clone, Copy)]
enum Half {
    Am,
    Pm,
}

/// A time in small letters without the half of the day behind it, and that half.
fn half_of(time: &str) -> (&str, Option<Half>) {
    [("am", Half::Am), ("a.m.", Half::Am), ("pm", Half::Pm), ("p.m.", Half::Pm)]
        .into_iter()
        .find_map(|(mark, half)| Some((time.strip_suffix(mark)?.trim_end(), Some(half))))
        .unwrap_or((time, None))
}

/// The hour of the day. 12 AM is midnight, 12 PM is noon; None for an hour that a clock of twelve hours does not show.
fn hour_of(shown: i8, half: Option<Half>) -> Option<i8> {
    let on_twelve = (1..=12).contains(&shown);
    match half {
        None => Some(shown),
        Some(Half::Am) => on_twelve.then_some(shown % 12),
        Some(Half::Pm) => on_twelve.then_some(shown % 12 + 12),
    }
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
