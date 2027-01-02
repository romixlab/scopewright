//! The times of the changes of digital channels, and the rate they go with. Logic 2 exports the time of each change, and
//! mostly no rate: a capture is then told as one of the rate that has a sample at every change.

use crate::curve::NANOS_A_SECOND;
use crate::told::Told;
use sw_capture::Tick;
use ww_si::exact_units::{Ratio64, Rounding, prefix::Nano};
use ww_si::units::Sample;
use ww_si::{Index, Nanos, Secs};

/// The longest step from sample to sample that is told: changes that lie on a coarser one say little of the rate.
const STEP_FINE_MAX: u64 = 1_000;

/// The time that a file writes as `number`, which counts seconds; `None` for no number, or a time that is not on the timeline.
pub fn nanos(number: f64) -> Option<Nanos<i64>> {
    Secs::try_new(number).ok()?.to_rounded::<Nano, i64>(Rounding::NearestAway)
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

    /// The grid that has every change, of the longest step that is told.
    pub fn grid(&self) -> Grid {
        let step = (1..=STEP_FINE_MAX).rev().find(|fine| self.step % fine == 0);
        Grid { period: step.and_then(Ratio64::int).unwrap_or(Ratio64::ONE) }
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
}

impl Grid {
    /// The grid of `rate` samples a second; `None` for a rate that no time is counted with.
    pub fn of_rate(rate: Ratio64) -> Option<Self> {
        NANOS_A_SECOND.checked_div(rate).map(|period| Self { period })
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

    fn step(common: &Common) -> (u64, u64) {
        common.grid().period.parts()
    }

    #[test]
    fn a_step_has_every_change() {
        assert_eq!(step(&common(&[0, 1_500, 4_000], 9_999)), (500, 1));
        assert_eq!(step(&common(&[-250, 0, 750], 800)), (250, 1), "counted from the first time");
        assert_eq!(step(&common(&[0, 7, 9], 10)), (1, 1));
        assert_eq!(step(&common(&[0], 0)), (1_000, 1), "one time alone");
        assert_eq!(step(&common(&[0, 1_000_000], 3_000_000)), (1_000, 1), "the longest there is");
    }

    #[test]
    fn a_long_file_keeps_its_step() {
        let hour = 3_600_000_000_000;
        assert_eq!(step(&common(&[0, 7], hour)), (7, 1));
        // all the time there is
        let longest = common(&[i64::MIN + 1, 0, 8], i64::MAX);
        assert_eq!(step(&longest), (1, 1));
        assert_eq!(longest.grid().at(longest.length()).get(), longest.length().get());
    }

    #[test]
    fn a_rate_gives_its_own_samples() {
        let rate = Ratio64::int(24_000_000).expect("above zero");
        let grid = Grid::of_rate(rate).expect("a grid");
        assert_eq!(grid.period.parts(), (125, 3));
        // the nearest sample, as a time in whole nanoseconds is a little off
        assert_eq!([0, 41, 42, 83, 1_000].map(|at| grid.at(Nanos::new(at)).get()), [0, 1, 1, 2, 24]);
    }

    #[test]
    fn a_time_that_is_none_is_refused() {
        assert_eq!(nanos(0.5).map(Nanos::get), Some(500_000_000));
        assert!([f64::NAN, f64::INFINITY, 1e300].into_iter().all(|at| nanos(at).is_none()));
    }
}
