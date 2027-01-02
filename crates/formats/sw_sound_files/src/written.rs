//! The times a sound file writes in words: "yyyy-mm-dd", with "hh:mm:ss" or without.

use ww_si::prefix::{Nano, One};
use ww_si::units::{Hour, Minute, Second};
use ww_si::{Days, Fixed, Nanos, Range, Secs};

/// Digits of a second's fraction that are read: to the nanosecond.
const FRACTION_DIGITS_MAX: usize = 9;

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

/// A time as a file writes it: what it says, and no more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// The day, since 1970-01-01.
    // spirit-level: allow(C0035) counted from 1970, not the day of a month that parse_date checks
    pub day: Days<i32>,
    /// The time of the day; none where only the day is written.
    pub time: Option<DayTime>,
}

/// A time of the day as a file writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayTime {
    /// Since midnight, below 24 h.
    pub since_midnight: Nanos<u64>,
    /// What its last digit counts: 1 s for a time in whole seconds.
    pub known_to: Nanos<u64>,
    /// How far its clock is ahead of UTC; none where no zone is written, or one by a name.
    pub ahead: Option<Secs<i32>>,
}

impl Written {
    /// Reads "yyyy-mm-dd", then a "T" or a space and "hh:mm:ss" where `text` holds a time, then a fraction of the second and
    /// "Z" or how far the clock is ahead of UTC, as "+01:00", where they are written. None for anything else.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim_end_matches(['\0', ' ']).trim_start();
        let day = parse_date(text.get(..10)?)?.to::<One, i32>()?;
        let rest = text.get(10..)?;
        let time = if rest.is_empty() {
            None
        } else {
            Some(day_time(rest.strip_prefix(['T', ' '])?)?)
        };
        Some(Self { day, time })
    }

    /// Since the Unix epoch, on the clock it was read from: UTC where that says how far it is ahead. Midnight where only the
    /// day is written. None past the year 2262.
    pub fn since_epoch(&self) -> Option<Nanos<i64>> {
        let day = self.day.convert::<Second, Nano, i64>()?;
        let Some(time) = self.time else { return Some(day) };
        let ahead = time.ahead.unwrap_or(Secs::new(0)).to::<Nano, i64>()?;
        day.checked_add(time.since_midnight.to::<Nano, i64>()?)?.checked_sub(ahead)
    }
}

/// The time of the day `text` begins with: "hh:mm:ss", a fraction and a zone.
fn day_time(text: &str) -> Option<DayTime> {
    let whole = parse_time(text.get(..8)?)?.to::<Nano, u64>()?;
    let rest = text.get(8..)?;
    let (fraction, known_to, rest) = match rest.strip_prefix(['.', ',']) {
        Some(digits) => fraction(digits)?,
        None => (Nanos::new(0), Nanos::new(1_000_000_000), rest),
    };
    Some(DayTime {
        since_midnight: whole.checked_add(fraction)?,
        known_to,
        ahead: ahead(rest.trim_start()),
    })
}

/// The fraction of a second whose digits `text` begins with, what the last of them counts, and the text after them. Digits
/// past the nanosecond are left out. None for a text without a digit.
fn fraction(text: &str) -> Option<(Nanos<u64>, Nanos<u64>, &str)> {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let digits = text.get(..end.min(FRACTION_DIGITS_MAX))?;
    let missing = u32::try_from(FRACTION_DIGITS_MAX - digits.len()).ok()?;
    let known_to = 10_u64.pow(missing);
    Some((Nanos::new(digits.parse::<u64>().ok()? * known_to), Nanos::new(known_to), text.get(end..)?))
}

/// How far a clock is ahead of UTC by the zone `text`: "Z", "+01:00", "+0100" or "+01". None for any other text.
fn ahead(text: &str) -> Option<Secs<i32>> {
    if text.eq_ignore_ascii_case("z") {
        return Some(Secs::new(0));
    }
    let (is_behind, text) = match text.strip_prefix('-') {
        Some(text) => (true, text),
        None => (false, text.strip_prefix('+')?),
    };
    let ahead = before_seconds_field(&with_colon(text)?)?.to::<One, i32>()?;
    Some(if is_behind { Secs::new(-ahead.get()) } else { ahead })
}

/// The hours and minutes of `text`, "01:00", "0100" or "01", as "01:00".
fn with_colon(text: &str) -> Option<String> {
    if !text.chars().all(|c| c.is_ascii_digit() || c == ':') {
        return None;
    }
    let minutes = match text.get(2..)? {
        "" => "00",
        rest => rest.strip_prefix(':').unwrap_or(rest),
    };
    (minutes.len() == 2).then_some(format!("{}:{minutes}", text.get(..2)?))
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
    use super::{DayTime, Written, parse, written_time};
    use ww_si::{Days, Nanos, Secs};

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

    #[test]
    fn a_written_time_says_no_more_than_the_file() {
        let read = |text: &str| Written::read(text).expect("a time");
        let time = |text: &str| read(text).time.expect("a time of the day");
        assert_eq!(read("2026-12-17"), Written { day: Days::new(20_804), time: None });
        let plain = DayTime {
            since_midnight: Nanos::new(48_300_000_000_000),
            known_to: Nanos::new(1_000_000_000),
            ahead: None,
        };
        assert_eq!(time("2026-12-17 13:25:00\0"), plain, "no zone is guessed");
        assert_eq!(time("2026-12-17 13:25:00 CET"), plain, "nor one looked up");
        assert_eq!(time("2026-12-17T13:25:00Z"), DayTime { ahead: Some(Secs::new(0)), ..plain });
        for zone in ["+01:00", "+0100", "+01", " +01:00"] {
            assert_eq!(time(&format!("2026-12-17T13:25:00{zone}")).ahead, Some(Secs::new(3600)), "{zone}");
        }
        assert_eq!(time("2026-12-17T13:25:00-05:30").ahead, Some(Secs::new(-19_800)));
        for zone in ["+", "+1", "+01:", "+01:0", "+25:00", "+01:60", "+01:00:00", "++1:00", "1:00"] {
            assert_eq!(time(&format!("2026-12-17T13:25:00{zone}")).ahead, None, "{zone}");
        }
    }

    #[test]
    fn a_fraction_says_how_exactly_a_time_is_known() {
        let time = |text| {
            Written::read(text)
                .and_then(|written| written.time)
                .map(|t| (t.since_midnight.get(), t.known_to.get(), t.ahead))
        };
        assert_eq!(time("1970-01-01 00:00:01.25Z"), Some((1_250_000_000, 10_000_000, Some(Secs::new(0)))));
        assert_eq!(time("1970-01-01 00:00:00,1234567891"), Some((123_456_789, 1, None)), "to the nanosecond");
        assert_eq!(time("1970-01-01 00:00:00."), None);
    }

    #[test]
    fn a_zone_moves_a_time_to_utc() {
        let at = |text| Written::read(text).and_then(|written| written.since_epoch()).map(|at| at.get() / 1_000_000_000);
        assert_eq!(at("1970-01-02"), Some(86_400));
        assert_eq!(at("1970-01-02T00:00:10+01:00"), Some(82_810));
        assert_eq!(at("1970-01-01T00:00:10-01:00"), Some(3610));
        assert_eq!(at("9999-12-31"), None, "past what nanoseconds count");
        for text in [
            "",
            "2026",
            "2026-13-01",
            "2026-12-17x13:25:00",
            "2026-12-17 24:00:00",
            "2026-12-17 13:25",
        ] {
            assert_eq!(Written::read(text), None, "{text}");
        }
    }
}
