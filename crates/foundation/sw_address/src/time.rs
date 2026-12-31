//! Times as a link writes them: seconds with up to nine decimals on a clock of a recording, moments on UTC.

use crate::{Clock, Span};
use core::fmt;
use jiff::Timestamp;
use ww_si::Nanos;

/// What stands between the two ends of a range.
const BETWEEN: &str = "..";
/// Most digits after the point: a time is whole nanoseconds.
const DECIMALS_MAX: usize = 9;
/// Nanoseconds in a second.
const SECOND: i128 = 1_000_000_000;

/// Writes `span` on `clock`: one time for a moment, else both ends.
pub(crate) fn write(f: &mut fmt::Formatter<'_>, clock: Clock, span: Span) -> fmt::Result {
    write_one(f, clock, span.from())?;
    if span.from() == span.to() {
        return Ok(());
    }
    f.write_str(BETWEEN)?;
    write_one(f, clock, span.to())
}

fn write_one(f: &mut fmt::Formatter<'_>, clock: Clock, at: Nanos<i64>) -> fmt::Result {
    let at = at.get();
    if clock == Clock::Utc {
        // every i64 of nanoseconds lies in the years 1677 to 2262, which jiff holds
        let moment = Timestamp::from_nanosecond(i128::from(at)).map_err(|_| fmt::Error)?;
        return write!(f, "{moment}");
    }
    let (size, second) = (u128::from(at.unsigned_abs()), SECOND.unsigned_abs());
    let sign = if at < 0 { "-" } else { "" };
    write!(f, "{sign}{}", size / second)?;
    let mut part = size % second;
    if part == 0 {
        return Ok(());
    }
    let mut width = DECIMALS_MAX;
    while part.is_multiple_of(10) {
        part /= 10;
        width -= 1;
    }
    write!(f, ".{part:0width$}")
}

/// The span that `text` writes on `clock`; `None` for no time, and for an end before its start.
pub(crate) fn read(text: &str, clock: Clock) -> Option<Span> {
    let (from, to) = text.split_once(BETWEEN).unwrap_or((text, text));
    Span::new(read_one(from, clock)?, read_one(to, clock)?)
}

fn read_one(text: &str, clock: Clock) -> Option<Nanos<i64>> {
    match clock {
        Clock::Utc => i64::try_from(text.parse::<Timestamp>().ok()?.as_nanosecond()).ok().map(Nanos::new),
        Clock::Run(_) => seconds(text),
    }
}

/// The time that `text` writes in decimal seconds.
fn seconds(text: &str) -> Option<Nanos<i64>> {
    let (sign, size) = text.strip_prefix('-').map_or((1, text), |size| (-1, size));
    let (whole, part) = size.split_once('.').unwrap_or((size, "0"));
    let is_number = |digits: &str| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    if !is_number(whole) || !is_number(part) || part.len() > DECIMALS_MAX {
        return None;
    }
    // u64 bounds the digits, so nothing below overflows
    let whole = i128::from(whole.parse::<u64>().ok()?);
    let zeros = u32::try_from(DECIMALS_MAX - part.len()).ok()?;
    let part = i128::from(part.parse::<u64>().ok()?) * 10_i128.pow(zeros);
    i64::try_from(sign * (whole * SECOND + part)).ok().map(Nanos::new)
}
