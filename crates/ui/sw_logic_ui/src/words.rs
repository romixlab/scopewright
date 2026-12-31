//! Rates, depths and thresholds as a person reads and types them, and the rates an analyzer is offered at.

use exact_units::format::{Digits, Format};
use exact_units::units as unit;
use exact_units::{Fraction, Unit as _};
use ww_logic_analyzer::LaCapabilitiesOwned;
use ww_si::units::Sample;
use ww_si::{Bytes, Count, Hertz, Hz, Overflow, Prefix, Rounding, Volt};

use crate::draft::Threshold;

/// The digits a length is rounded to where its exact text is long.
const LENGTH_DIGITS: u8 = 4;
/// The longest exact text of a length, its unit included.
const LENGTH_CHARS_MAX: usize = 10;
/// The nanoseconds of a second, which the time between two samples is counted in.
// spirit-level: allow(exact-units-in-bodies) the denominator of a fraction of integers, which keeps every digit
const NANOS_A_SECOND: u128 = 1_000_000_000;
/// The lowest rate offered beside the limits of the analyzer.
const RATE_MIN: Hz<u64> = Hz::new(1_000);
/// The steps of the offered rates within a power of ten.
const STEPS: [u64; 3] = [1, 2, 5];

/// `rate` in whole samples a second, what is left of one cut off; `None` for one below 1 Hz or past 64 bits.
pub(crate) fn whole_rate(rate: Hertz) -> Option<Hz<u64>> {
    let whole = rate.to_in::<u64>(Prefix::Unit, Rounding::Truncate, Overflow::Checked)?;
    (whole > 0).then_some(Hz::new(whole))
}

/// `rate` with its unit: `100 MHz`.
pub(crate) fn rate_text(rate: Hz<u64>) -> String {
    Format::new().digits(Digits::All).value(rate.get(), &unit::Hertz::EXPR).to_string()
}

/// `memory` with its unit: `1 MiB`.
pub(crate) fn memory_text(memory: Bytes<u32>) -> String {
    Format::new().readable().value(memory.get(), &unit::Byte::EXPR).to_string()
}

/// How long `samples` last at `rate`: `100 µs`; `None` at no rate.
pub(crate) fn length_text(samples: Count<Sample, u32>, rate: Hz<u64>) -> Option<String> {
    let period = sw_logic::rate::exact(Hertz::base(rate.get())).and_then(sw_logic::rate::period)?;
    let (num, den) = period.parts();
    let length = Fraction::checked_new(i128::from(samples.get()) * i128::from(num), u128::from(den) * NANOS_A_SECOND)?;
    let text = |digits| Format::new().digits(digits).value(length, &unit::Second::EXPR).to_string();
    let exact = text(Digits::All);
    // a length without an end comes with its repetend in brackets, or as a fraction
    let is_short = exact.chars().count() <= LENGTH_CHARS_MAX && !exact.contains(['[', '/']);
    Some(if is_short {
        exact
    } else {
        text(Digits::significant(LENGTH_DIGITS))
    })
}

/// The highest rate for `channels` channels at once; `None` when the analyzer does not take so many.
pub(crate) fn rate_max(can: &LaCapabilitiesOwned, channels: usize) -> Option<Hz<u64>> {
    let limits = can.rates.iter().filter(|limit| usize::from(limit.channels.get()) >= channels);
    limits.filter_map(|limit| whole_rate(limit.max_rate)).max()
}

/// The rates to choose from, highest first: the limits of the analyzer, and below its highest 1, 2 and 5 of each power of
/// ten.
pub(crate) fn rates(can: &LaCapabilitiesOwned) -> Vec<Hz<u64>> {
    let mut all: Vec<Hz<u64>> = can.rates.iter().filter_map(|limit| whole_rate(limit.max_rate)).collect();
    let highest = all.iter().copied().max().unwrap_or(Hz::new(0));
    let mut decade = Some(RATE_MIN);
    while let Some(from) = decade.filter(|from| *from <= highest) {
        let steps = STEPS.iter().filter_map(|step| from.checked_mul(*step));
        all.extend(steps.filter(|rate| *rate <= highest));
        decade = from.checked_mul(10);
    }
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.dedup();
    all
}

/// The samples `text` names: digits, which spaces and `_` may group, and `k` or `M` for thousands and millions.
///
/// # Errors
///
/// What is wrong with it.
pub(crate) fn read_samples(text: &str) -> Result<Count<Sample, u32>, String> {
    let digits: String = text.chars().filter(|c| !c.is_whitespace() && *c != '_').collect();
    let (digits, times) = match digits.strip_suffix(['k', 'K']) {
        Some(digits) => (digits, 1_000),
        None => digits.strip_suffix('M').map_or((digits.as_str(), 1), |digits| (digits, 1_000_000)),
    };
    let count: u32 = digits.parse().map_err(|why| format!("no number of samples: {why}"))?;
    let all = count.checked_mul(times).ok_or_else(|| format!("more than {} samples", u32::MAX))?;
    Ok(Count::new(all))
}

/// The threshold `text` names in volts; `None` for an empty text, the device's own.
///
/// # Errors
///
/// What is wrong with it.
pub(crate) fn read_threshold(text: &str) -> Result<Option<Threshold>, String> {
    let digits = text.trim().trim_end_matches(['V', 'v']).trim_end();
    if digits.is_empty() {
        return Ok(None);
    }
    let typed = digits.parse::<f64>().map(Volt::base).map_err(|why| format!("no voltage: {why}"))?;
    let millivolts = typed.to_in::<i32>(Prefix::Milli, Rounding::NearestEven, Overflow::Checked);
    let millivolts = millivolts.ok_or_else(|| "no voltage an input has".to_owned())?;
    Ok(Some(Threshold::new(millivolts)))
}

/// `threshold` in volts, as it can be typed: `1.65 V`.
pub(crate) fn threshold_text(threshold: Threshold) -> String {
    format!("{threshold:#}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draft::tests::analyzer;

    #[test]
    fn a_depth_tells_how_long_it_lasts() {
        let length = |samples, rate| length_text(Count::new(samples), Hz::new(rate));
        assert_eq!(length(10_000, 100_000_000).as_deref(), Some("100 µs"));
        assert_eq!(length(150, 100_000_000).as_deref(), Some("1.5 µs"));
        assert_eq!(length(1, 48_000_000).as_deref(), Some("20.83 ns"));
        assert_eq!(length(10, 0), None);
    }

    #[test]
    fn the_rates_offered_begin_at_the_highest_and_name_the_limits() {
        let mega = |rate: &Hz<u64>| rate.get() / 1_000_000;
        let all = rates(&analyzer());
        assert_eq!(all.iter().take(5).map(mega).collect::<Vec<_>>(), [100, 50, 24, 20, 10]);
        assert_eq!(all.last(), Some(&RATE_MIN));
        assert_eq!(rate_max(&analyzer(), 4), Some(Hz::new(100_000_000)));
        assert_eq!(rate_max(&analyzer(), 5), Some(Hz::new(24_000_000)));
        assert_eq!(rate_max(&analyzer(), 7), None);
        assert_eq!(rate_text(Hz::new(24_000_000)), "24 MHz");
        assert_eq!(memory_text(analyzer().memory), "1 MiB");
    }

    #[test]
    fn samples_are_read_with_groups_and_thousands() {
        let read = |text| read_samples(text).ok().map(|samples| samples.get());
        assert_eq!(read("10 000"), Some(10_000));
        assert_eq!(read("1_000"), Some(1_000));
        assert_eq!(read("64k"), Some(64_000));
        assert_eq!(read("2M"), Some(2_000_000));
        for wrong in ["", "k", "-1", "1.5k", "5000M", "ten"] {
            assert_eq!(read(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn a_threshold_is_read_in_volts_and_written_as_typed() {
        assert_eq!(read_threshold("1.65"), Ok(Some(Threshold::new(1_650))));
        assert_eq!(read_threshold(" 0.8 V"), Ok(Some(Threshold::new(800))));
        assert_eq!(read_threshold(" "), Ok(None));
        for wrong in ["high", "NaN", "1e99"] {
            assert!(read_threshold(wrong).is_err(), "{wrong}");
        }
        assert_eq!(threshold_text(Threshold::new(1_650)), "1.65 V");
    }
}
