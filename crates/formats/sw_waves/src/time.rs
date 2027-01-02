//! The times of a file: its step, and where a time stands on the timeline.

use core::fmt;
use sw_items::wave::{WaveFemtos, WaveTime};
use ww_si::units::Item;
use ww_si::{Count, Fixed, Hours, Minutes, Nanos, Rounding, prefix, units};

/// Femtoseconds in a nanosecond.
const FEMTOS_PER_NANO: u64 = 1_000_000;
/// A femtosecond is ten to the power of minus this many seconds.
const FEMTO_DIGITS: i32 = 15;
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

    /// What it has beyond its nanosecond, in femtoseconds.
    fn femtos(self) -> u64 {
        match self.beyond {
            WaveTime::After(femtos) => u64::from(femtos.get()),
            _ => 0,
        }
    }
}

/// A file whose times are too fine for its length: in the coarsest step that holds each of them exactly, the last is past
/// the largest number of a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLong {
    /// That step.
    pub step: Fixed<units::Second, prefix::Femto, u64>,
}

impl fmt::Display for TooLong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let step = self.step.get();
        let femtos = u128::from(i64::MAX.unsigned_abs()) * u128::from(step);
        // a step is a nanosecond at most, so this has room, and so has each longer unit
        let most = Nanos::new(u64::try_from(femtos / u128::from(FEMTOS_PER_NANO)).expect("a time of the timeline has room"));
        let whole: Minutes<u64> = most.convert_rounded(Rounding::NearestEven).expect("fewer than nanoseconds");
        let hours: Hours<u64> = whole.convert_rounded(Rounding::Floor).expect("fewer than minutes");
        let rest = whole.saturating_sub(hours.convert().expect("no more than the minutes"));
        write!(
            f,
            "The simulation is too long for its steps of {step} fs: with them it can last {} h {} min at most. Write it \
             with a coarser time precision, or a shorter part of it.",
            hours.get(),
            rest.get()
        )
    }
}

impl core::error::Error for TooLong {}

/// Why a time of a file is not gone to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// It is before the one that holds.
    Back,
    /// It is past the end of the timeline.
    Past,
    /// With it the file is too long for its steps.
    TooLong(TooLong),
}

/// The time that holds while a file is read.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Times {
    step: Step,
    /// The time as the file counts it.
    count: Count<Item, u64>,
    now: Moment,
    /// The coarsest step that holds each time so far exactly, a nanosecond at most.
    common: Fixed<units::Second, prefix::Femto, u64>,
}

impl Times {
    /// The zero of a file whose times count in `step`.
    pub(crate) fn new(step: Step) -> Self {
        Self {
            step,
            count: Count::new(0),
            now: Moment::ZERO,
            common: Fixed::new(FEMTOS_PER_NANO),
        }
    }

    /// The time that holds.
    pub(crate) fn now(&self) -> Moment {
        self.now
    }

    /// Goes to the time `count` of the file.
    ///
    /// # Errors
    ///
    /// [Stop] where it stays at the time before.
    pub(crate) fn go(&mut self, count: Count<Item, u64>) -> Result<(), Stop> {
        if count < self.count {
            return Err(Stop::Back);
        }
        let now = self.step.moment(count).ok_or(Stop::Past)?;
        let common = common_divisor(self.common.get(), now.femtos());
        // times only rise, so if the last has room in the step they share, so do those before it
        let steps = i64::try_from(FEMTOS_PER_NANO / common).ok();
        let steps = steps.and_then(|steps| now.at.get().checked_mul(steps));
        let beyond = i64::try_from(now.femtos() / common).ok();
        if steps.zip(beyond).and_then(|(steps, beyond)| steps.checked_add(beyond)).is_none() {
            return Err(Stop::TooLong(TooLong { step: Fixed::new(common) }));
        }
        (self.count, self.now, self.common) = (count, now, Fixed::new(common));
        Ok(())
    }
}

/// The largest number that divides both, where `first` is not 0.
fn common_divisor(first: u64, second: u64) -> u64 {
    let (mut large, mut small) = (first, second);
    while small != 0 {
        (large, small) = (small, large % small);
    }
    large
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

    /// The step of ten to the power of `exponent` seconds; `None` for one finer than a femtosecond, and for a very long one.
    pub(crate) fn of_exponent(exponent: i8) -> Option<Self> {
        let digits = u32::try_from(i32::from(exponent) + FEMTO_DIGITS).ok()?;
        Some(Self(Fixed::new(10_u64.checked_pow(digits)?)))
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
    use super::{Moment, Step, Stop, Times, TooLong};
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

    /// Goes to the times `counts` of a file with this `step`, and says where that stops.
    fn go(step: &str, counts: &[u64]) -> Result<(), Stop> {
        let mut times = Times::new(Step::of(step).expect("a step"));
        counts.iter().try_for_each(|count| times.go(Count::new(*count)))
    }

    #[test]
    fn a_file_is_as_long_as_the_steps_it_needs_allow() {
        let last = i64::MAX.unsigned_abs();
        assert_eq!(go("1 fs", &[1, last]), Ok(()));
        let stop = go("1 fs", &[1, last + 1]).expect_err("it is too long");
        let Stop::TooLong(too_long) = stop else { panic!("{stop:?}") };
        assert!(too_long.to_string().contains("steps of 1 fs"), "{too_long}");
        assert!(too_long.to_string().contains("2 h 34 min"), "{too_long}");
        // the file counts in femtoseconds, and its times are whole picoseconds or nanoseconds
        assert_eq!(go("1 fs", &[1_000, last / 1_000 * 1_000 + 2_000]), Ok(()));
        assert_eq!(go("1 fs", &[1_000_000, u64::MAX / 1_000_000 * 1_000_000]), Ok(()));
        // a time that is fine at the end needs the fine step for the whole file
        let late = go("1 fs", &[1_000_000, last / 1_000_000 * 1_000_000 + 1_000_001]);
        assert_eq!(late, Err(Stop::TooLong(TooLong { step: ww_si::Fixed::new(1) })));
        assert_eq!(go("1 ns", &[5, 4]), Err(Stop::Back));
        assert_eq!(go("1 ns", &[u64::MAX]), Err(Stop::Past));
    }

    #[test]
    fn a_power_of_ten_is_a_step() {
        let of = |exponent| Step::of_exponent(exponent);
        assert_eq!((of(-15), of(-12), of(-9)), (Step::of("1 fs"), Step::of("1 ps"), Step::of("1 ns")));
        assert_eq!((of(0), of(2)), (Step::of("1 s"), Step::of("100 s")));
        assert_eq!((of(-16), of(5), of(i8::MIN), of(i8::MAX)), (None, None, None, None));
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
