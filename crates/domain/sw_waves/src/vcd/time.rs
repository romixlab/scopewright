//! The times of a file: its step, and where a time stands on the timeline.

use sw_items::wave::{WaveFemtos, WaveTime};
use ww_si::units::Item;
use ww_si::{Count, Fixed, Nanos, prefix, units};

/// Femtoseconds in a nanosecond.
const FEMTOS_PER_NANO: u64 = 1_000_000;
/// The units a step may have, with their femtoseconds.
const UNITS: [(&str, u64); 6] = [
    ("fs", 1),
    ("ps", 1_000),
    ("ns", FEMTOS_PER_NANO),
    ("us", 1_000_000_000),
    ("ms", 1_000_000_000_000),
    ("s", 1_000_000_000_000_000),
];

/// The time that a file counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step(Fixed<units::Second, prefix::Femto, u64>);

/// A time of the file: the nanosecond it stands at, and what it has beyond that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// The nanosecond, from the zero of the file.
    pub at: Nanos<i64>,
    /// What it has beyond.
    pub beyond: WaveTime,
}

impl Moment {
    /// The zero of a file.
    pub const ZERO: Self = Self { at: Nanos::new(0), beyond: WaveTime::Whole };
}

impl Default for Step {
    /// A nanosecond, as other programs take it for a file without a step.
    fn default() -> Self {
        Self(Fixed::new(FEMTOS_PER_NANO))
    }
}

impl Step {
    /// The step that `text` says: `1ns`, `10 ps`; `None` for another text and for a step of nothing.
    pub fn of(text: &str) -> Option<Self> {
        let text = text.trim();
        let unit = text.trim_start_matches(|letter: char| letter.is_ascii_digit());
        let number: u64 = text.strip_suffix(unit)?.parse().ok()?;
        let unit = unit.trim_start();
        let (_, femtos) = UNITS.iter().find(|(name, _)| name.eq_ignore_ascii_case(unit))?;
        let femtos = number.checked_mul(*femtos).filter(|femtos| *femtos > 0)?;
        Some(Self(Fixed::new(femtos)))
    }

    /// Whether times may lie between two nanoseconds.
    pub fn is_fine(self) -> bool {
        self.0.get() % FEMTOS_PER_NANO != 0
    }

    /// Where the time `count` of the file stands, exactly; `None` past the end of the timeline, some 292 years. Its last
    /// nanosecond is past it too, as what stands there has no time after it.
    pub fn moment(self, count: Count<Item, u64>) -> Option<Moment> {
        let femtos = u128::from(count.get()) * u128::from(self.0.get());
        let at = i64::try_from(femtos / u128::from(FEMTOS_PER_NANO)).ok().filter(|at| *at < i64::MAX)?;
        let beyond = u32::try_from(femtos % u128::from(FEMTOS_PER_NANO)).ok()?;
        let beyond = if beyond == 0 {
            WaveTime::Whole
        } else {
            WaveTime::After(WaveFemtos::new(beyond))
        };
        Some(Moment { at: Nanos::new(at), beyond })
    }
}

#[cfg(test)]
mod tests {
    use super::{Moment, Step};
    use sw_items::wave::{WaveFemtos, WaveTime};
    use ww_si::{Count, Nanos};

    fn at(step: &str, count: u64) -> Option<(i64, u32)> {
        let moment = Step::of(step).expect("a step").moment(Count::new(count))?;
        let beyond = match moment.beyond {
            WaveTime::After(femtos) => femtos.get(),
            _ => 0,
        };
        Some((moment.at.get(), beyond))
    }

    #[test]
    fn a_time_stands_where_the_file_says_to_the_femtosecond() {
        assert_eq!(at("1ns", 7), Some((7, 0)));
        assert_eq!(at("10 us", 3), Some((30_000, 0)));
        assert_eq!(at("1 ps", 1_234), Some((1, 234_000)));
        assert_eq!(at("100fs", 12_345), Some((1, 234_500)));
        assert_eq!(at("1 fs", 999_999), Some((0, 999_999)));
        assert_eq!(at("1 s", 9_223_372_036), Some((9_223_372_036_000_000_000, 0)));
        assert_eq!(at("1 s", 9_223_372_037), None, "past the end of the timeline");
        assert_eq!(at("100 s", u64::MAX), None);
        let last = i64::MAX.unsigned_abs();
        assert_eq!(at("1 ns", last - 1), Some((i64::MAX - 1, 0)));
        assert_eq!(at("1 ns", last), None, "nothing comes after it");
    }

    #[test]
    fn a_step_that_says_nothing_is_none() {
        for text in [
            "",
            "ns",
            "0 ns",
            "1 parsec",
            "-1 ns",
            "1.5 ns",
            "99999999999999999999 fs",
            "9999999999 s",
        ] {
            assert_eq!(Step::of(text), None, "{text}");
        }
        assert!(Step::of("1 ps").is_some_and(Step::is_fine) && !Step::default().is_fine());
        assert_eq!(Step::default().moment(Count::new(5)), Some(Moment { at: Nanos::new(5), beyond: WaveTime::Whole }));
        assert_ne!(WaveTime::After(WaveFemtos::new(1)), WaveTime::Whole);
    }
}
