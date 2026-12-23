//! Times and spans in words, for the entries of a lane's menu and the heads of result lanes.

use eventfull_view::ruler::{APPROX, Grid, WallShape, fmt_wall};
use eventfull_view::time_text;
use sw_api_types::{SessionTime, TimeRange};
use sw_capture::Tick;
use ww_si::Nanos;
use ww_si::exact_units::prefix::Micro;

/// Ticks of the session's clock a second: nanoseconds.
const PER_S: i128 = 1_000_000_000;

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

/// `span` in words, its start as the ruler reads it and its length: "20:46:18.1, 1.26 s". The start is UTC where the
/// ruler reads dates, `wall_zero` the UTC of session time 0, else session time. A span under a second has its start to
/// the millisecond.
pub(crate) fn span_words(span: TimeRange, wall_zero: Option<Tick>) -> String {
    let length = i128::from(span.end.raw()).saturating_sub(i128::from(span.start.raw()));
    let digits = if length < PER_S { 3 } else { 1 };
    let length = time_text::duration_of(length, PER_S).to_string();
    // the head has no room for how near a figure is: every start and length in it is rounded
    let length = length.trim_start_matches(APPROX);
    match at_words(span.start, wall_zero, digits) {
        Some(start) => format!("{start}, {length}"),
        None => length.to_owned(),
    }
}

/// `at` as the ruler reads it, with `digits` decimals; `None` for a clock no ruler reads.
fn at_words(at: SessionTime, wall_zero: Option<Tick>, digits: u32) -> Option<String> {
    let grid = Grid::of_rate(PER_S, 1)?;
    let at = Tick(at.raw().saturating_add(wall_zero.map_or(0, |zero| zero.0)));
    let text = fmt_wall(grid.tick(at), &grid, WallShape::Fraction(digits), wall_zero.is_some());
    // a date comes before the time of day
    let time = text.rsplit_once(' ').map_or(text.as_str(), |(_, time)| time);
    Some(time.trim_start_matches(APPROX).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Nanos;

    /// `length` ns from `start` ns of the session.
    fn span(start: i64, length: i64) -> TimeRange {
        let at = |ns: i64| SessionTime::new(Nanos::new(ns));
        TimeRange::new(at(start), at(start + length)).expect("a range")
    }

    /// 24 December 2026, 20:46:18 UTC.
    const EVENING: Tick = Tick(1_798_145_178_000_000_000);

    #[test]
    fn a_dated_span_is_named_by_the_time_of_day_and_its_length() {
        assert_eq!(span_words(span(120_000_000, 1_260_000_000), Some(EVENING)), "20:46:18.1, 1.26 s");
        assert_eq!(
            span_words(span(0, 1_159_659_000), Some(EVENING)),
            "20:46:18.0, 1.16 s",
            "as many digits for a whole second"
        );
        let zero = Tick(EVENING.0 + 82_014_460_000_000);
        assert_eq!(
            span_words(span(-82_014_460_000_000, 1_260_000_000), Some(zero)),
            "20:46:18.0, 1.26 s",
            "a span long before the session's zero"
        );
    }

    #[test]
    fn an_undated_span_is_named_by_session_time() {
        assert_eq!(span_words(span(78_120_000_000, 1_260_000_000), None), "00:01:18.1, 1.26 s");
        assert_eq!(
            span_words(span(10_000_000, 20_000_000), None),
            "00:00:00.010, 20 ms",
            "a short one to the millisecond"
        );
    }
}
