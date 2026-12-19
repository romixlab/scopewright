//! The time a Broadcast WAV file says it was made: the origination date and time of its `bext` chunk (FILE-3); and
//! the creation date of a WAV file's `LIST` `INFO` chunk, its `ICRD` (FILE-4).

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
/// Most bytes of an `ICRD` read: a date and time with a zone takes about 30.
const CREATED_MAX: u32 = 64;

/// An hour of the day, 0 to 23.
type HourOfDay = Fixed<Hour, One, i64, Range<0, 23>>;
/// A minute of the hour, 0 to 59.
type MinuteOfHour = Fixed<Minute, One, i64, Range<0, 59>>;
/// A second of the minute, 0 to 59.
type SecondOfMinute = Fixed<Second, One, i64, Range<0, 59>>;

/// The time the WAV file at `path` was made, in UTC since the Unix epoch, as its `bext` chunk says; `None` for a file
/// that is no WAV, has no `bext` chunk, or holds no date and time in it, or one before [DATED_FROM](sw_items::tape::DATED_FROM).
pub fn origination(path: &Path) -> Option<Nanos<i64>> {
    riff_times(path).bext
}

/// The times a WAV file says it was made, each where it says one.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RiffTimes {
    /// Its `bext` chunk's origination date and time.
    pub(crate) bext: Option<Nanos<i64>>,
    /// Its `LIST` `INFO` chunk's creation date (`ICRD`), with the time where it holds one, else at midnight.
    pub(crate) created: Option<Nanos<i64>>,
}

/// The times the WAV file at `path` says it was made, UTC since the Unix epoch; none for a file that is no WAV, and
/// none where a time is before [DATED_FROM](sw_items::tape::DATED_FROM).
pub(crate) fn riff_times(path: &Path) -> RiffTimes {
    let mut times = RiffTimes::default();
    let Ok(mut file) = File::open(path) else {
        return times;
    };
    let mut head = [0u8; 12];
    if file.read_exact(&mut head).is_err() || !(head.starts_with(b"RIFF") || head.starts_with(b"RF64")) || &head[8..] != b"WAVE" {
        return times;
    }
    for _ in 0..CHUNKS_MAX {
        let mut chunk = [0u8; 8];
        if file.read_exact(&mut chunk).is_err() {
            break;
        }
        let len = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let Ok(at) = file.stream_position() else { break };
        if chunk.starts_with(b"bext") {
            times.bext = times.bext.or_else(|| stamp(&mut file, len));
        } else if chunk.starts_with(b"LIST") {
            times.created = times.created.or_else(|| created(&mut file, len));
        }
        // A chunk is padded to an even length.
        let next = at.saturating_add(u64::from(len)).saturating_add(u64::from(len & 1));
        if file.seek(SeekFrom::Start(next)).is_err() {
            break;
        }
    }
    RiffTimes {
        bext: times.bext.filter(sw_items::tape::is_date),
        created: times.created.filter(sw_items::tape::is_date),
    }
}

/// The creation date of the `LIST` chunk of `len` bytes at the file's position, when it is an `INFO` list holding an
/// `ICRD`.
fn created(file: &mut File, len: u32) -> Option<Nanos<i64>> {
    let mut form = [0u8; 4];
    file.read_exact(&mut form).ok()?;
    if &form != b"INFO" {
        return None;
    }
    let size = sub_chunk(file, *b"ICRD", len.checked_sub(4)?)?;
    let mut text = vec![0u8; usize::try_from(size.min(CREATED_MAX)).ok()?];
    file.read_exact(&mut text).ok()?;
    written_time(std::str::from_utf8(&text).ok()?)
}

/// The size of the first sub-chunk `id` among the `left` bytes of a list from the file's position, the file read to
/// its data; `None` when none of the first [CHUNKS_MAX] is.
fn sub_chunk(file: &mut File, id: [u8; 4], mut left: u32) -> Option<u32> {
    for _ in 0..CHUNKS_MAX {
        let mut sub = [0u8; 8];
        file.read_exact(&mut sub).ok()?;
        let size = u32::from_le_bytes([sub[4], sub[5], sub[6], sub[7]]);
        if sub.starts_with(&id) {
            return Some(size);
        }
        let padded = size.checked_add(size & 1)?;
        left = left.checked_sub(8)?.checked_sub(padded)?;
        file.seek(SeekFrom::Current(i64::from(padded))).ok()?;
        if left < 8 {
            return None;
        }
    }
    None
}

/// The time a tag written by hand or by a tool says: "yyyy-mm-dd", then a "T" or a space and "hh:mm:ss" where it
/// holds a time, at midnight where it does not; what follows the seconds, a fraction or a zone, is left out. UTC
/// since the Unix epoch.
pub(crate) fn written_time(text: &str) -> Option<Nanos<i64>> {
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
