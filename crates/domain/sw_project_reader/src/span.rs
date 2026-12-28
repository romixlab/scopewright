//! Spans of time as a caller writes them, counted from the start of a run.

use crate::ProjectError;
use sw_capture::{Tick, TickSpan};
use ww_quantity::{DynUnit, parse_quantity};
use ww_si::prefix::Nano;
use ww_si::{Nanos, Rounding, Secs};

/// The longest unit of time counted exactly, in seconds: more than a year.
const UNIT_MAX: f64 = 1e8;

/// A span from the start of a run; an end left out is where the track begins or ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// Where it starts, inside it.
    pub start: Option<Nanos<i64>>,
    /// Where it stops, outside it.
    pub stop: Option<Nanos<i64>>,
}

impl Span {
    /// The ticks of the span in a run that starts at `origin`.
    ///
    /// # Errors
    ///
    /// [ProjectError::Refused] for one that stops before it starts.
    pub(crate) fn ticks(self, origin: Tick) -> Result<TickSpan, ProjectError> {
        let at = |nanos: Nanos<i64>| Tick(origin.0.saturating_add(nanos.get()));
        let (start, stop) = (self.start.map_or(Tick(i64::MIN), at), self.stop.map_or(Tick(i64::MAX), at));
        TickSpan::new(start, stop).ok_or_else(|| ProjectError::Refused("the span stops before it starts".to_owned()))
    }
}

/// `seconds` in nanoseconds, to the nearest.
///
/// # Errors
///
/// [ProjectError::Refused] for no number, and for one past the 292 years nanoseconds count.
// spirit-level: allow(exact-units-quantity) a number as a program wrote it, NaN included: it gets its type here
pub fn nanos_of_number(seconds: f64) -> Result<Nanos<i64>, ProjectError> {
    let time = Secs::try_new(seconds).ok().and_then(|time| time.to_rounded::<Nano, i64>(Rounding::NearestAway));
    time.ok_or_else(|| ProjectError::Refused(format!("{seconds} s is no time a run has")))
}

/// The time `text` writes with its unit: `2.5 ms`, `3 s`.
///
/// # Errors
///
/// [ProjectError::Refused] for text that is no time, a number without a unit included.
pub fn nanos_of_text(text: &str) -> Result<Nanos<i64>, ProjectError> {
    let refused = |why: &str| ProjectError::Refused(format!("{text:?} is no time: {why}"));
    let second = DynUnit::from_name("Second").map_err(|why| refused(&why))?;
    let time = parse_quantity(text, Some(&second)).map_err(|why| refused(&why))?;
    // with the unit left out parse_quantity takes a number as seconds: a text says its unit
    if text.trim_end().ends_with(|last: char| last.is_ascii_digit() || last == '.') {
        return Err(refused("it has no unit"));
    }
    let scale = time.prefix.magnitude().and_then(|prefix| prefix.to_ratio()).zip(time.unit.factor());
    let (prefix, unit) = scale.ok_or_else(|| refused("its scale is unknown"))?;
    // the parsed number may be a 32-bit float, 400 ns off at 10 s: the number is read as written
    let number = text.trim_end_matches(|last: char| !last.is_ascii_digit() && last != '.');
    match exact_time(number.trim(), prefix, unit) {
        Some(time) => Ok(time),
        None => nanos_of_number(time.to_si_f64().ok_or_else(|| refused("its scale is unknown"))?),
    }
}

/// The decimal `number` of units of `num / den * unit` seconds, in nanoseconds to the nearest. `None` for one with an
/// exponent, for a unit of no whole seconds, and past what the numbers here hold.
fn exact_time(number: &str, (num, den): (u128, u128), unit: f64) -> Option<Nanos<i64>> {
    let unit = (unit.fract() == 0.0 && (1.0..=UNIT_MAX).contains(&unit)).then_some(unit as i128)?;
    let (digits, parts) = decimal(number)?;
    let den = i128::try_from(den).ok()?.checked_mul(parts)?;
    let scale = i128::try_from(num).ok()?.checked_mul(unit)?.checked_mul(1_000_000_000)?;
    nearest(digits.checked_mul(scale)?, den).map(Nanos::new)
}

/// The decimal `number` as a whole number and the power of ten it is divided by: `2.5` is 25 and 10.
fn decimal(number: &str) -> Option<(i128, i128)> {
    let number = number.replace('_', "");
    let (whole, part) = number.split_once('.').unwrap_or((&number, ""));
    let digits = format!("{whole}{part}").parse().ok()?;
    Some((digits, 10_i128.checked_pow(u32::try_from(part.len()).ok()?)?))
}

/// `dividend / divisor` to the nearest whole number, a half away from zero; `divisor` is above zero.
fn nearest(dividend: i128, divisor: i128) -> Option<i64> {
    let half = (divisor / 2) * dividend.signum();
    i64::try_from(dividend.checked_add(half)?.checked_div(divisor)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_read_with_its_unit() {
        for (text, nanos) in [("2.5 ms", 2_500_000), ("3 s", 3_000_000_000), ("40ns", 40), ("-1 us", -1_000)] {
            assert_eq!(nanos_of_text(text).ok(), Some(Nanos::new(nanos)), "{text}");
        }
        for text in ["", "2", "2.", "fast", "3 V", "1e300 s"] {
            assert!(matches!(nanos_of_text(text), Err(ProjectError::Refused(_))), "{text:?}");
        }
    }

    #[test]
    fn a_time_is_exact_to_the_nanosecond() {
        for (text, nanos) in [
            ("10.501 s", 10_501_000_000),
            ("9.999s", 9_999_000_000),
            ("-0.1 s", -100_000_000),
            ("1.5 min", 90_000_000_000),
            ("1e-3 s", 1_000_000),
            ("0.4 ns", 0),
            ("-0.6 ns", -1),
            // 317 years would not fit, 200 do: far past what a double keeps to the nanosecond
            ("-6307200000.123456789 s", -6_307_200_000_123_456_789),
        ] {
            assert_eq!(nanos_of_text(text).ok(), Some(Nanos::new(nanos)), "{text}");
        }
    }

    #[test]
    fn seconds_round_to_the_nearest_nanosecond() {
        assert_eq!(nanos_of_number(0.1 + 0.2).ok(), Some(Nanos::new(300_000_000)));
        for wrong in [f64::NAN, f64::INFINITY, -1e300, 9.3e9] {
            assert!(nanos_of_number(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_span_counts_from_the_start_of_its_run() {
        let span = |start, stop| Span { start: Some(Nanos::new(start)), stop: Some(Nanos::new(stop)) };
        assert_eq!(span(5, 9).ticks(Tick(100)).ok(), TickSpan::new(Tick(105), Tick(109)));
        assert!(span(9, 5).ticks(Tick(0)).is_err());
        assert_eq!(Span::default().ticks(Tick(7)).ok(), TickSpan::new(Tick(i64::MIN), Tick(i64::MAX)));
    }
}
