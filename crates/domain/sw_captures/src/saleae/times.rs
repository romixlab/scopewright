//! The grid that the changes of digital channels are put on. Logic 2 exports the time of each change, and no rate.

use crate::curve::NANOS_A_SECOND;
use crate::recording::tick;
use crate::told::Told;
use sw_capture::Tick;
use ww_si::exact_units::Ratio64;
use ww_si::units::{Channel, Sample};
use ww_si::{Count, Index, Nanos};

/// Most levels a lane is filled with: samples times channels.
pub const LEVELS_MAX: u64 = 1 << 32;
/// The longest step that is taken for the sake of whole steps, where finer ones are free.
const STEP_FINE_MAX: u64 = 1_000;
/// The latest time of a file in seconds: the nanoseconds of the timeline end there.
const SECONDS_MAX: f64 = 9.2e9;

/// `seconds` in whole nanoseconds; `None` for no number, or a time that is not on the timeline.
pub fn nanos(seconds: f64) -> Option<Nanos<i64>> {
    if !seconds.is_finite() || seconds.abs() > SECONDS_MAX {
        return None;
    }
    #[expect(clippy::cast_possible_truncation, reason = "below 2^63, as it is checked")]
    let nanos = (seconds * 1e9).round() as i64;
    Some(Nanos::new(nanos))
}

/// What the times of all changes have in common.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Common {
    first: Option<i64>,
    last: i64,
    /// The longest step that all changes lie on, counted from the first time; 0 before the second time.
    step: u64,
}

impl Common {
    /// A change at `at`; the first one is where the file begins.
    pub fn change(&mut self, at: Nanos<i64>) {
        let first = *self.first.get_or_insert(at.get());
        self.step = divisor(self.step, at.get().abs_diff(first));
        self.last = self.last.max(at.get()).max(first);
    }

    /// The file goes on until `at`, without a change there.
    pub fn until(&mut self, at: Nanos<i64>) {
        let first = *self.first.get_or_insert(at.get());
        self.last = self.last.max(at.get()).max(first);
    }

    /// Where the file begins; `None` without a time.
    pub fn first(&self) -> Option<Nanos<i64>> {
        self.first.map(Nanos::new)
    }

    /// The nanoseconds from the first time to the last.
    pub fn length(&self) -> Nanos<u64> {
        Nanos::new(self.last.abs_diff(self.first.unwrap_or(self.last)))
    }

    /// The grid for `channels` channels: one that has every change exactly, where the levels are not too many for it.
    pub fn grid(&self, channels: Count<Channel, u32>) -> Grid {
        let levels = u128::from(self.length().get()) * u128::from(channels.get());
        // a length of 64 bits and a count of channels of 32 leave 64 bits of steps
        let least = u64::try_from(levels.div_ceil(u128::from(LEVELS_MAX))).unwrap_or(u64::MAX).max(1);
        let step = self.step.max(1);
        let fine = (least..=STEP_FINE_MAX).rev().find(|fine| step % fine == 0);
        // the changes lie on the longest step they have in common too
        let whole = fine.or_else(|| (self.step >= least).then_some(step));
        let period = Ratio64::int(whole.unwrap_or(least)).unwrap_or(NANOS_A_SECOND);
        Grid { period, is_exact: whole.is_some() }
    }
}

/// The greatest number that divides both.
fn divisor(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A grid of samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    /// The nanoseconds from one sample to the next.
    pub period: Ratio64,
    /// Whether every change lies on it.
    pub is_exact: bool,
}

impl Grid {
    /// The grid of `rate` samples a second, for `length` of `channels` channels: each sample, or as many as there may be.
    pub fn of_rate(rate: Ratio64, length: Nanos<u64>, channels: Count<Channel, u32>) -> Option<Self> {
        let period = NANOS_A_SECOND.checked_div(rate)?;
        let grid = Self { period, is_exact: true };
        let levels = u128::from(grid.at(length).get()) * u128::from(channels.get());
        let every = u64::try_from(levels.div_ceil(u128::from(LEVELS_MAX))).ok()?;
        if every <= 1 {
            return Some(grid);
        }
        let period = period.checked_mul(Ratio64::int(every)?)?;
        Some(Self { period, is_exact: false })
    }

    /// The sample that is nearest to the time `after` the first one.
    pub fn at(&self, after: Nanos<u64>) -> Index<Sample, u64> {
        let (num, den) = self.period.parts();
        let num = u128::from(num.max(1));
        let sample = (u128::from(after.get()) * u128::from(den) + num / 2) / num;
        Index::new(u64::try_from(sample).unwrap_or(u64::MAX))
    }

    /// The samples a second.
    pub fn rate(&self) -> Ratio64 {
        NANOS_A_SECOND.checked_div(self.period).unwrap_or(Ratio64::ONE)
    }

    /// Says what the grid does to the times.
    pub(crate) fn tell(&self, told: &mut Told) {
        let step = tick(Tick(0), self.period, Index::new(1)).0.max(1);
        if !self.is_exact {
            told.doubt(format!("The changes are rounded to steps of {step} ns, as the file is too long for finer ones."));
        }
    }
}

/// Where a file that begins at `first` begins on the timeline, which has no time before its zero, and whether it was moved.
pub(crate) fn start(first: Nanos<i64>, told: &mut Told) -> Tick {
    if first.get() < 0 {
        told.note("The times of the file count from its trigger. On the timeline it begins at 0 instead.");
    }
    Tick(first.get().max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn common(times: &[i64], until: i64) -> Common {
        let mut common = Common::default();
        times.iter().for_each(|at| common.change(Nanos::new(*at)));
        common.until(Nanos::new(until));
        common
    }

    fn step(common: &Common, channels: u32) -> ((u64, u64), bool) {
        let grid = common.grid(Count::new(channels));
        (grid.period.parts(), grid.is_exact)
    }

    #[test]
    fn a_step_has_every_change_exactly() {
        assert_eq!(step(&common(&[0, 1_500, 4_000], 9_999), 8), ((500, 1), true));
        assert_eq!(step(&common(&[-250, 0, 750], 800), 8), ((250, 1), true), "counted from the first time");
        assert_eq!(step(&common(&[0, 7, 9], 10), 1), ((1, 1), true));
        assert_eq!(step(&common(&[0], 0), 1), ((1, 1), true), "one time alone");
    }

    #[test]
    fn a_long_file_gets_as_fine_a_step_as_it_may() {
        let hour = 3_600_000_000_000;
        // 7 ns alone would be 5e11 samples
        let (step_of_hour, is_exact) = step(&common(&[0, 7], hour), 1);
        assert_eq!((step_of_hour, is_exact), ((839, 1), false));
        // all the time there is, in as many channels as there may be
        let longest = common(&[i64::MIN + 1, 0, 7], i64::MAX);
        let levels = longest.grid(Count::new(256)).at(longest.length()).get() * 256;
        assert!(levels <= LEVELS_MAX + 256, "{levels} levels");
        // the changes lie on whole milliseconds
        assert_eq!(step(&common(&[0, 1_000_000], hour * 24), 16), ((1_000_000, 1), true));
    }

    #[test]
    fn a_rate_gives_its_own_samples() {
        let rate = Ratio64::int(24_000_000).expect("above zero");
        let grid = Grid::of_rate(rate, Nanos::new(1_000_000_000), Count::new(1)).expect("a grid");
        assert_eq!((grid.period.parts(), grid.is_exact), ((125, 3), true));
        // the nearest sample, as a time in whole nanoseconds is a little off
        assert_eq!([0, 41, 42, 83, 1_000].map(|at| grid.at(Nanos::new(at)).get()), [0, 1, 1, 2, 24]);
        let long = Grid::of_rate(rate, Nanos::new(1_000_000_000_000), Count::new(1)).expect("a grid");
        assert!(!long.is_exact, "24 billion samples are too many");
    }

    #[test]
    fn a_time_that_is_none_is_refused() {
        assert_eq!(nanos(0.5).map(Nanos::get), Some(500_000_000));
        assert!([f64::NAN, f64::INFINITY, 1e300].into_iter().all(|at| nanos(at).is_none()));
    }
}
