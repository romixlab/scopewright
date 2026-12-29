//! The times a sound file writes in words: "yyyy-mm-dd", with "hh:mm:ss" or without.

use ww_si::prefix::{Nano, One};
use ww_si::units::{Hour, Minute, Second};
use ww_si::{Days, Fixed, Nanos, Range, Secs};

/// An hour of the day, 0 to 23.
type HourOfDay = Fixed<Hour, One, i64, Range<0, 23>>;
/// A minute of the hour, 0 to 59.
type MinuteOfHour = Fixed<Minute, One, i64, Range<0, 59>>;
/// A second of the minute, 0 to 59.
type SecondOfMinute = Fixed<Second, One, i64, Range<0, 59>>;

/// The time a tag written by hand or by a tool says: "yyyy-mm-dd", then a "T" or a space and "hh:mm:ss" where it
/// holds a time, at midnight where it does not; what follows the seconds, a fraction or a zone, is left out. UTC
/// since the Unix epoch.
pub fn written_time(text: &str) -> Option<Nanos<i64>> {
    let text = text.trim_end_matches(['\0', ' ']).trim_start();
    let date = text.get(..10)?;
    let rest = text.get(10..)?;
    let secs = if rest.is_empty() {
        parse_date(date)?.convert::<Second, One, i64>()?
    } else {
        let time = rest.strip_prefix(['T', ' '])?.get(..8)?;
        parse(date, time)?
    };
    secs.to::<Nano, i64>()
}

/// Seconds since the Unix epoch of `date` ("yyyy-mm-dd") and `time` ("hh:mm:ss"), UTC.
pub fn parse(date: &str, time: &str) -> Option<Secs<i64>> {
    let days = parse_date(date)?.convert::<Second, One, i64>()?;
    days.checked_add(parse_time(time)?)
}

/// The number written at `at` of `text`.
fn field(text: &str, at: std::ops::Range<usize>) -> Option<i64> {
    text.get(at)?.parse::<i64>().ok()
}

/// Whether `text` holds `separator` at both `first` and `second`.
fn separated(text: &str, separator: &str, (first, second): (usize, usize)) -> bool {
    text.get(first..=first) == Some(separator) && text.get(second..=second) == Some(separator)
}

/// Days from the epoch to `date` ("yyyy-mm-dd").
fn parse_date(date: &str) -> Option<Days<i64>> {
    if !separated(date, "-", (4, 7)) {
        return None;
    }
    let (month, day) = (field(date, 5..7)?, field(date, 8..10)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_from_civil(field(date, 0..4)?, month, day))
}

/// Seconds from midnight to `time` ("hh:mm:ss").
fn parse_time(time: &str) -> Option<Secs<i64>> {
    if !separated(time, ":", (2, 5)) {
        return None;
    }
    before_seconds_field(time)?.checked_add(SecondOfMinute::try_new(field(time, 6..8)?).ok()?.unbounded())
}

/// Seconds from midnight to the hour and minute of `time` ("hh:mm:ss").
fn before_seconds_field(time: &str) -> Option<Secs<i64>> {
    let hours = HourOfDay::try_new(field(time, 0..2)?).ok()?.unbounded().convert::<Second, One, i64>()?;
    let minutes = MinuteOfHour::try_new(field(time, 3..5)?).ok()?.unbounded().convert::<Second, One, i64>()?;
    hours.checked_add(minutes)
}

/// Days from 1970-01-01 to the given day of the proleptic Gregorian calendar.
const fn days_from_civil(year: i64, month: i64, day: i64) -> Days<i64> {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Days::new(era * 146_097 + day_of_era - 719_468)
}

#[cfg(test)]
mod tests {
    use super::{parse, written_time};
    use ww_si::Secs;

    #[test]
    fn a_written_date_counts_from_midnight_and_a_time_from_its_seconds() {
        let at = |text| written_time(text).map(|t| t.get() / 1_000_000_000);
        assert_eq!(at("2026-12-17"), Some(1_797_465_600));
        assert_eq!(at("2026-12-17T13:25:00Z"), Some(1_797_513_900));
        assert_eq!(at("2026-12-17 13:25:00.5+01:00\0"), Some(1_797_513_900), "a fraction and a zone left out");
        assert_eq!(at("2026"), None, "a year alone");
        assert_eq!(at("2026-12-17x13:25:00"), None);
    }

    #[test]
    fn a_date_and_time_count_seconds_from_the_epoch() {
        assert_eq!(parse("1970-01-01", "00:00:00"), Some(Secs::new(0)));
        assert_eq!(parse("2000-03-01", "00:00:01"), Some(Secs::new(951_868_801)));
        assert_eq!(parse("2026-12-17", "13:25:00"), Some(Secs::new(1_797_513_900)));
        assert_eq!(parse("1969-12-31", "23:59:59"), Some(Secs::new(-1)));
    }

    #[test]
    fn a_blank_or_impossible_stamp_is_none() {
        assert_eq!(parse("          ", "        "), None);
        assert_eq!(parse("2026-13-01", "00:00:00"), None);
        assert_eq!(parse("2026-12-17", "24:00:00"), None);
        assert_eq!(parse("2026/12/17", "00:00:00"), None);
    }
}
