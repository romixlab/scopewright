//! The time a Broadcast WAV file says it was made: the origination date and time of its `bext` chunk (FILE-3).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use ww_si::prefix::{Nano, One};
use ww_si::units::{Hour, Minute, Second};
use ww_si::{Days, Fixed, Nanos, Range, Secs};

/// Most chunks looked through before the file is taken to have no `bext` chunk.
const CHUNKS_MAX: u32 = 64;
/// Where the origination date starts in a `bext` chunk: after the description, originator and its reference.
const DATE_AT: usize = 256 + 32 + 32;
/// Bytes the origination date and time take: "yyyy-mm-dd" and "hh:mm:ss".
const STAMP_LEN: usize = 10 + 8;

/// An hour of the day, 0 to 23.
type HourOfDay = Fixed<Hour, One, i64, Range<0, 23>>;
/// A minute of the hour, 0 to 59.
type MinuteOfHour = Fixed<Minute, One, i64, Range<0, 59>>;
/// A second of the minute, 0 to 59.
type SecondOfMinute = Fixed<Second, One, i64, Range<0, 59>>;

/// The time the WAV file at `path` was made, in UTC since the Unix epoch, as its `bext` chunk says; `None` for a file
/// that is no WAV, has no `bext` chunk, or holds no date and time in it.
pub fn origination(path: &Path) -> Option<Nanos<i64>> {
    let mut file = File::open(path).ok()?;
    let mut head = [0u8; 12];
    file.read_exact(&mut head).ok()?;
    if !(head.starts_with(b"RIFF") || head.starts_with(b"RF64")) || &head[8..] != b"WAVE" {
        return None;
    }
    for _ in 0..CHUNKS_MAX {
        let mut chunk = [0u8; 8];
        file.read_exact(&mut chunk).ok()?;
        let len = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        if chunk.starts_with(b"bext") {
            return stamp(&mut file, len);
        }
        // A chunk is padded to an even length.
        let skip = i64::from(len) + i64::from(len & 1);
        file.seek(SeekFrom::Current(skip)).ok()?;
    }
    None
}

/// The time of the `bext` chunk of `len` bytes at the file's position.
fn stamp(file: &mut File, len: u32) -> Option<Nanos<i64>> {
    if usize::try_from(len).ok()? < DATE_AT + STAMP_LEN {
        return None;
    }
    file.seek(SeekFrom::Current(i64::try_from(DATE_AT).ok()?)).ok()?;
    let mut text = [0u8; STAMP_LEN];
    file.read_exact(&mut text).ok()?;
    let text = std::str::from_utf8(&text).ok()?;
    let (date, time) = text.split_at_checked(10)?;
    parse(date, time)?.to::<Nano, i64>()
}

/// Seconds since the Unix epoch of `date` ("yyyy-mm-dd") and `time` ("hh:mm:ss"), UTC.
fn parse(date: &str, time: &str) -> Option<Secs<i64>> {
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
    use super::parse;
    use ww_si::Secs;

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
