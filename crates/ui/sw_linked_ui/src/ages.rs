//! Lengths of time as a person reads them, for the age of a value.

use sw_api_types::SessionSpan;
use sw_api_types::ww_si::Nanos;

/// How long `span` is either way, to about three digits.
pub fn span(span: SessionSpan) -> String {
    nanos(Nanos::new(span.get().unsigned_abs()))
}

/// How long `time` is, in the unit that suits it.
pub fn nanos(time: Nanos<u64>) -> String {
    let count = time.get();
    const UNITS: [(u64, &str); 4] = [(60_000_000_000, "min"), (1_000_000_000, "s"), (1_000_000, "ms"), (1_000, "µs")];
    let Some((one, unit)) = UNITS.into_iter().find(|(one, _)| count >= *one) else {
        return format!("{count} ns");
    };
    let tenths = count / (one / 10);
    let (whole, rest) = (tenths / 10, tenths % 10);
    if whole >= 10 || rest == 0 {
        format!("{whole} {unit}")
    } else {
        format!("{whole}.{rest} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_age_is_told_in_the_unit_that_suits_it() {
        let told = |count| span(SessionSpan::new(count));
        assert_eq!(told(0), "0 ns");
        assert_eq!(told(42_000_000), "42 ms");
        assert_eq!(told(42_900_000), "42 ms");
        assert_eq!(told(1_250_000), "1.2 ms");
        assert_eq!(told(250_000), "250 µs");
        assert_eq!(told(1_500_000_000), "1.5 s");
        assert_eq!(told(600_000_000_000), "10 min");
    }
}
