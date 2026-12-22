//! Times and spans in words, for the entries of a lane's menu and the heads of result lanes.

use sw_api_types::{SessionTime, TimeRange};
use ww_si::exact_units::prefix::{Micro, Nano};
use ww_si::{Nanos, Rounding};

/// `time` in words: "250 µs", "5 ms", "1.5 s", "10 min", "1 h"; a time of no whole microsecond in nanoseconds.
pub fn time_words(time: Nanos<u64>) -> String {
    let Some(micros) = time.to::<Micro, u64>() else {
        return format!("{} ns", time.get());
    };
    let micros = micros.get();
    for (unit, scale) in [("h", 3_600_000_000), ("min", 60_000_000)] {
        if micros >= scale && micros.is_multiple_of(scale) {
            return format!("{} {unit}", micros / scale);
        }
    }
    let (unit, scale) = match micros {
        1_000_000.. => ("s", 1_000_000),
        1_000.. => ("ms", 1_000),
        _ => return format!("{micros} µs"),
    };
    let whole = micros / scale;
    let rest = micros % scale;
    if rest == 0 {
        return format!("{whole} {unit}");
    }
    let fraction = format!("{:0width$}", rest, width = if scale == 1_000 { 3 } else { 6 });
    format!("{whole}.{} {unit}", fraction.trim_end_matches('0'))
}

/// `span` in words: "10 ms – 30 ms", from the session's zero, each end to the nearest microsecond.
pub(crate) fn span_words(span: TimeRange) -> String {
    format!("{} – {}", at_words(span.start), at_words(span.end))
}

/// `at` in words from the session's zero, to the nearest microsecond: "1.5 s", "-20 ms" before it.
fn at_words(at: SessionTime) -> String {
    let raw = at.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let exact = Nanos::new(raw.unsigned_abs());
    let near = exact.to_rounded::<Micro, u64>(Rounding::NearestAway).and_then(|micros| micros.to::<Nano, u64>());
    format!("{sign}{}", time_words(near.unwrap_or(exact)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `at_words` rounds to the nearest microsecond, ties away from zero (TL-255): locks the typed rounding `at_words`
    /// moved to, in place of a plain scale constant.
    #[test]
    fn at_words_rounds_to_the_nearest_microsecond_ties_away_from_zero() {
        let at = |ns: i64| SessionTime::new(Nanos::new(ns));
        assert_eq!(at_words(at(1_499)), "1 µs", "below the tie, down");
        assert_eq!(at_words(at(1_500)), "2 µs", "a tie, away from zero");
        assert_eq!(at_words(at(2_500)), "3 µs", "a tie, away from zero");
        assert_eq!(at_words(at(-2_500)), "-3 µs", "a tie before zero, away from zero");
    }
}
