//! Spans of time as a caller writes them, counted from the start of a run.

use crate::ProjectError;
use sw_capture::{Tick, TickSpan};
use ww_quantity::{DynUnit, parse_quantity};
use ww_si::Nanos;

/// Nanoseconds a second.
const NANOS: f64 = 1e9;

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
pub fn nanos_of_seconds(seconds: f64) -> Result<Nanos<i64>, ProjectError> {
    let nanos = (seconds * NANOS).round();
    // the greatest i64 rounds up as a double, so it is outside
    if nanos.is_nan() || nanos < i64::MIN as f64 || nanos >= i64::MAX as f64 {
        return Err(ProjectError::Refused(format!("{seconds} s is no time a run has")));
    }
    Ok(Nanos::new(nanos as i64))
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
    nanos_of_seconds(time.to_si_f64().ok_or_else(|| refused("its scale is unknown"))?)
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
    fn seconds_round_to_the_nearest_nanosecond() {
        assert_eq!(nanos_of_seconds(0.1 + 0.2).ok(), Some(Nanos::new(300_000_000)));
        for wrong in [f64::NAN, f64::INFINITY, -1e300, 9.3e9] {
            assert!(nanos_of_seconds(wrong).is_err(), "{wrong}");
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
