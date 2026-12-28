//! Session time as the ruler reads it, for the words a panel shows and a time a person types; a date in UTC for a
//! session whose time 0 is known (FILE-13).

use sw_api::sw_api_types::SessionTime;
use ww_si::exact_units::Rounding;
use ww_si::exact_units::prefix::{Milli, One};
use ww_si::{Nanos, Secs};

/// `at` as the ruler reads session time: hours, minutes, seconds and thousandths, before the start with a minus.
pub fn text(at: SessionTime) -> String {
    const MINUTE: Secs<u64> = Secs::new(60);
    const HOUR: Secs<u64> = Secs::new(3600);
    let sign = if at.raw() < 0 { "-" } else { "" };
    let since = Nanos::<u64>::new(at.raw().unsigned_abs());
    let whole = since.to_saturating::<One, u64>(Rounding::Truncate);
    let frac = since.saturating_sub(whole.to_saturating(Rounding::Truncate));
    let frac = frac.to_saturating::<Milli, u64>(Rounding::Truncate).get();
    let (h, min, s) = (whole.get() / HOUR.get(), whole.get() % HOUR.get() / MINUTE.get(), whole.get() % MINUTE.get());
    format!("{sign}{h:02}:{min:02}:{s:02}.{frac:03}")
}

/// `at` as a date and time in UTC, to the thousandth, in a session whose time 0 is `zero` after the Unix epoch:
/// `2026-12-17 13:25:00.000`; as [text] writes it for a date past the years a date reaches.
pub fn date_text(at: SessionTime, zero: Nanos<i64>) -> String {
    let since = i128::from(at.raw()) + i128::from(zero.get());
    jiff::Timestamp::from_nanosecond(since).map_or_else(
        |_| text(at),
        |stamp| jiff::tz::TimeZone::UTC.to_datetime(stamp).strftime("%Y-%m-%d %H:%M:%S%.3f").to_string(),
    )
}

/// `at`, a time after the Unix epoch, as the time of day in UTC: `14:03:12 UTC`; its seconds past the years a date
/// reaches.
pub fn time_of_day(at: Nanos<i64>) -> String {
    in_utc(at, "%H:%M:%S UTC")
}

/// `at`, a time after the Unix epoch, as a day and a time to the minute in UTC: `26 Dec 2026, 14:03 UTC`; its seconds past
/// the years a date reaches.
pub fn day_and_time(at: Nanos<i64>) -> String {
    in_utc(at, "%-d %b %Y, %H:%M UTC")
}

/// `at`, a time after the Unix epoch, in UTC as `format` says; as [text] writes it past the years a date reaches.
fn in_utc(at: Nanos<i64>, format: &str) -> String {
    jiff::Timestamp::from_nanosecond(i128::from(at.get())).map_or_else(
        |_| text(SessionTime::new(at)),
        |stamp| jiff::tz::TimeZone::UTC.to_datetime(stamp).strftime(format).to_string(),
    )
}

/// The session time `typed` names in a session whose time 0 is `zero` after the Unix epoch: a date and time in UTC as
/// [date_text] writes it, its seconds or time optional, else a session time as [parse] reads it; `None` for anything
/// else.
pub fn parse_at(typed: &str, zero: Nanos<i64>) -> Option<SessionTime> {
    let Ok(date) = typed.trim().parse::<jiff::civil::DateTime>() else {
        return parse(typed);
    };
    let stamp = jiff::tz::TimeZone::UTC.to_timestamp(date).ok()?;
    let since = stamp.as_nanosecond().checked_sub(i128::from(zero.get()))?;
    Some(SessionTime::new(Nanos::new(i64::try_from(since).ok()?)))
}

/// Most fields a typed time has: hours, minutes and seconds.
const FIELDS_MAX: usize = 3;
/// Most digits a typed fraction of a second has: down to nanoseconds.
const FRACTION_DIGITS_MAX: usize = 9;
/// One minute, and the seconds one field of a typed time holds more than the next.
const MINUTE: Secs<i64> = Secs::new(60);

/// The session time `typed` names as [text] writes it: `[-]h:mm:ss[.fff]`, `m:ss[.fff]` or seconds `s[.fff]`; `None`
/// for anything else.
pub fn parse(typed: &str) -> Option<SessionTime> {
    let typed = typed.trim();
    let (before, typed) = typed.strip_prefix('-').map_or((false, typed), |rest| (true, rest));
    let (whole, fraction) = typed.split_once('.').unwrap_or((typed, ""));
    let whole: Nanos<i64> = whole_part(whole)?.convert()?;
    let since = whole.checked_add(fraction_of(fraction)?)?;
    let at = if before { Nanos::new(0).checked_sub(since)? } else { since };
    Some(SessionTime::new(at))
}

/// The whole seconds `h:m:s`, `m:s` or `s` names.
fn whole_part(whole: &str) -> Option<Secs<i64>> {
    let fields: Vec<&str> = whole.split(':').collect();
    if fields.len() > FIELDS_MAX {
        return None;
    }
    fields
        .into_iter()
        .try_fold(Secs::new(0), |sum, field| sum.checked_mul(MINUTE.get())?.checked_add(Secs::new(digits(field)?)))
}

/// The fraction of a second `fraction` names, its digits after the point.
fn fraction_of(fraction: &str) -> Option<Nanos<i64>> {
    if fraction.is_empty() {
        return Some(Nanos::new(0));
    }
    if fraction.len() > FRACTION_DIGITS_MAX {
        return None;
    }
    Some(Nanos::new(digits(&format!("{fraction:0<FRACTION_DIGITS_MAX$}"))?))
}

/// The number `field` names in decimal digits alone.
fn digits(field: &str) -> Option<i64> {
    if field.is_empty() || !field.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    field.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{date_text, day_and_time, parse, parse_at, text};
    use sw_api::sw_api_types::SessionTime;
    use ww_si::Nanos;

    fn at(since: i64) -> SessionTime {
        SessionTime::new(Nanos::new(since))
    }

    #[test]
    fn a_time_reads_as_the_ruler_writes_it() {
        assert_eq!(parse("00:00:05.250"), Some(at(5_250_000_000)));
        assert_eq!(parse("1:02:03"), Some(at(3_723_000_000_000)));
        assert_eq!(parse("2:30"), Some(at(150_000_000_000)));
        assert_eq!(parse(" 7.5 "), Some(at(7_500_000_000)));
        assert_eq!(parse("-00:00:01.000"), Some(at(-1_000_000_000)));
        for written in [at(0), at(-77_410_943_000_000), at(3_723_456_000_000)] {
            assert_eq!(parse(&text(written)), Some(written), "{}", text(written));
        }
        for bad in ["", "a", "1:2:3:4", "1.2.3", "::", "1.1234567890", "-"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_day_reads_with_its_minute_in_utc() {
        assert_eq!(day_and_time(Nanos::new(1_798_264_830_000_000_000)), "26 Dec 2026, 06:00 UTC");
    }

    #[test]
    fn a_date_reads_as_it_is_written_from_the_sessions_zero() {
        // 2026-12-17 00:00:00 UTC.
        let zero = Nanos::new(1_797_465_600_000_000_000);
        let written = at((13 * 3600 + 25 * 60) * 1_000_000_000 + 250_000_000);
        assert_eq!(date_text(written, zero), "2026-12-17 13:25:00.250");
        assert_eq!(parse_at("2026-12-17 13:25:00.250", zero), Some(written));
        assert_eq!(parse_at("2026-12-16 23:00", zero), Some(at(-3_600_000_000_000)), "a date before the start");
        assert_eq!(parse_at("2026-12-19", zero), Some(at(2 * 86_400_000_000_000)), "midnight of a date alone");
        assert_eq!(parse_at("00:00:05", zero), Some(at(5_000_000_000)), "a session time still reads");
        assert_eq!(parse_at("2026-13-01 00:00", zero), None, "no month 13");
    }
}
