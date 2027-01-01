//! A rate as a ratio of whole numbers, which times of samples are counted with.

use ww_si::exact_units::{Ratio64, Unbounded};
use ww_si::{Hertz, prefix};

/// The nanoseconds of a second: a session's clock ticks once in each.
const NANOS_A_SECOND: Ratio64 = Ratio64::int(1_000_000_000).expect("above zero");
/// The parts of a hertz a rate that is no whole number of them is rounded to.
const PARTS: u64 = 1_000;

/// `rate` in samples a second: exact in millihertz, rounded to them where a device gives a finer fraction. `None` for a rate
/// that is not above zero, or too high for a number of 64 bits.
#[must_use]
pub fn exact(rate: Hertz) -> Option<Ratio64> {
    if let Some(whole) = rate.to_fixed::<prefix::One, u64, Unbounded>() {
        return Ratio64::int(whole.get()).filter(|_| whole.get() > 0);
    }
    let parts = rate.to_f64_in(ww_si::Prefix::Milli).round();
    // above it, a float has no thousandths any more
    if !(1.0..=9.0e15).contains(&parts) {
        return None;
    }
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "between 1 and 9e15")]
    let parts = parts as u64;
    Ratio64::new(parts, PARTS)
}

/// The nanoseconds from one sample to the next at `rate`; `None` where no ratio holds it.
#[must_use]
pub fn period(rate: Ratio64) -> Option<Ratio64> {
    NANOS_A_SECOND.checked_div(rate)
}

/// The tick of the sample `sample`, from whole numbers, so that no rounding adds up.
pub(crate) fn tick(period: Ratio64, sample: u64) -> i64 {
    let (num, den) = period.parts();
    let ticks = u128::from(sample).saturating_mul(u128::from(num)) / u128::from(den.max(1));
    i64::try_from(ticks).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_is_exact_and_a_fraction_is_told_to_a_millihertz() {
        let parts = |rate| exact(rate).map(Ratio64::parts);
        assert_eq!(parts(Hertz::mega(100_u32)), Some((100_000_000, 1)));
        assert_eq!(parts(Hertz::base(12.5_f32)), Some((25, 2)));
        assert_eq!(parts(Hertz::base(0_u32)), None);
        assert_eq!(parts(Hertz::base(-5.5_f32)), None);
        assert_eq!(parts(Hertz::base(f32::NAN)), None);
        let period = period(exact(Hertz::mega(48_u32)).unwrap()).unwrap();
        assert_eq!(period.parts(), (125, 6), "20.83 ns, as a ratio");
    }
}
