//! A span of time as a number a person writes, the one place where the two convert.

use sw_api_types::SessionSpan;

/// A second.
pub const SECOND: SessionSpan = SessionSpan::new(1_000_000_000);
/// A thousandth of it.
pub const MILLISECOND: SessionSpan = SessionSpan::new(1_000_000);

/// How many of `one` are in `span`.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "a span a person writes is at most an hour, far below 2^53 ns"
)]
pub fn number_of(span: SessionSpan, one: SessionSpan) -> f64 {
    span.get() as f64 / one.get() as f64
}

/// So many (`number`) of `one`; `None` for no finite number and for a span longer than one holds.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "the end of an i64 is checked before"
)]
pub fn span_of(number: f64, one: SessionSpan) -> Option<SessionSpan> {
    let whole = (number * one.get() as f64).round();
    (whole.abs() < i64::MAX as f64).then(|| SessionSpan::new(whole as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_and_its_number_convert_both_ways() {
        let span = SessionSpan::new(2_500_000_000);
        assert_eq!(number_of(span, SECOND), 2.5);
        assert_eq!(span_of(2.5, SECOND), Some(span));
        assert_eq!(span_of(2_500.0, MILLISECOND), Some(span));
        for number in [f64::NAN, f64::INFINITY, 1e300] {
            assert_eq!(span_of(number, SECOND), None, "{number}");
        }
    }
}
