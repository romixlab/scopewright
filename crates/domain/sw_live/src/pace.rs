//! Which of the values of a track are kept: the device may send far more than a small lane can show.

use std::collections::VecDeque;
use sw_capture::Tick;
use ww_si::{Millis, Nanos};

/// Most of the newest kept values a late one is compared with: one from before them is dropped. The store sorts in a late
/// item among its newest 64 only.
const RECENT_MAX: usize = 32;
/// How many changes may follow each other at once before they are thinned. A property that changes rarely may change twice in
/// a moment, and the second value then holds for hours.
const CHANGES_AT_ONCE_MAX: i64 = 8;

/// How the values of a track are thinned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pace {
    /// Samples of something that changes all the time: one per `every` of the writer.
    Samples,
    /// Values sent after a change: one per `every` in the long run.
    Changes,
    /// Every value.
    All,
}

impl Pace {
    /// How much sooner than due a value is kept.
    fn slack(self, every: Nanos<i64>) -> Nanos<i64> {
        Nanos::new(match self {
            // the values of a device that keeps the pace come a little early and late by turns
            Self::Samples => every.get() / 4,
            Self::Changes => every.get().saturating_mul(CHANGES_AT_ONCE_MAX),
            Self::All => i64::MAX,
        })
    }
}

/// What becomes of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// It is kept.
    Keep,
    /// There is one near enough, or its place is gone.
    Drop,
}

/// The newest kept values of a track, and when the next is due.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Thinning {
    pace: Pace,
    /// Whether a late value may go to its place.
    late: bool,
    newest: Option<Tick>,
    due: Tick,
    /// The newest kept values since the last gap, in order of time.
    recent: VecDeque<Tick>,
}

impl Thinning {
    /// For a track whose newest value stands at `newest`, if it has one.
    pub(crate) fn new((pace, late): (Pace, bool), newest: Option<Tick>) -> Self {
        Self {
            pace,
            late,
            newest,
            due: Tick(i64::MIN),
            recent: VecDeque::with_capacity(RECENT_MAX),
        }
    }

    /// Where the newest kept value stands.
    pub(crate) fn newest(&self) -> Option<Tick> {
        self.newest
    }

    /// Another writer goes on, which gets a value each `every`.
    pub(crate) fn taken_over(&mut self, every: Millis<u32>) {
        if let Some(newest) = self.newest {
            self.due = later(newest, nanos(every));
        }
    }

    /// A gap follows the values so far: none goes in among them any more.
    pub(crate) fn cut(&mut self) {
        self.recent.clear();
    }

    /// Whether the value at `at` is kept, its writer getting one each `every`.
    pub(crate) fn take(&mut self, at: Tick, every: Millis<u32>) -> Verdict {
        let every = nanos(every);
        match self.newest {
            Some(newest) if at == newest => Verdict::Drop,
            Some(newest) if at < newest => self.take_late(at, every),
            _ => self.take_next(at, every),
        }
    }

    fn take_next(&mut self, at: Tick, every: Nanos<i64>) -> Verdict {
        if later(at, self.pace.slack(every)) < self.due {
            return Verdict::Drop;
        }
        self.due = later(self.due.max(at), every);
        self.keep(at);
        Verdict::Keep
    }

    /// The value at `at`, later than all kept ones, is kept though it came too soon.
    pub(crate) fn keep(&mut self, at: Tick) {
        self.newest = Some(at);
        if self.recent.len() == RECENT_MAX {
            self.recent.pop_front();
        }
        self.recent.push_back(at);
    }

    fn take_late(&mut self, at: Tick, every: Nanos<i64>) -> Verdict {
        let place = self.recent.partition_point(|kept| *kept < at);
        let near = every.get().saturating_sub(Pace::Samples.slack(every).get());
        let apart = |kept: Option<&Tick>| kept.is_some_and(|kept| kept.0.saturating_sub(at.0).saturating_abs() >= near.max(1));
        let before = place.checked_sub(1).and_then(|before| self.recent.get(before));
        // without a value before it, it may lie before a gap or past what the store sorts
        if !self.late || !apart(before) || !apart(self.recent.get(place)) {
            return Verdict::Drop;
        }
        if self.recent.len() == RECENT_MAX {
            self.recent.pop_front();
        }
        let place = self.recent.partition_point(|kept| *kept < at);
        self.recent.insert(place, at);
        Verdict::Keep
    }
}

/// `at` and `time` after it.
fn later(at: Tick, time: Nanos<i64>) -> Tick {
    Tick(at.0.saturating_add(time.get()))
}

/// `every` in nanoseconds.
pub(crate) fn nanos(every: Millis<u32>) -> Nanos<i64> {
    Nanos::new(i64::from(every.get()).saturating_mul(1_000_000))
}

#[cfg(test)]
mod tests {
    use super::{CHANGES_AT_ONCE_MAX, Pace, RECENT_MAX, Thinning, Verdict};
    use sw_capture::Tick;
    use ww_si::Millis;

    const EVERY: Millis<u32> = Millis::new(50);
    const MS: i64 = 1_000_000;

    /// How many of the values at `times`, in microseconds, are kept.
    fn kept(thinning: &mut Thinning, times: impl IntoIterator<Item = i64>) -> usize {
        let taken = times.into_iter().map(|at| thinning.take(Tick(at * 1_000), EVERY));
        taken.filter(|verdict| *verdict == Verdict::Keep).count()
    }

    #[test]
    fn samples_are_thinned_to_one_per_time() {
        let mut thinning = Thinning::new((Pace::Samples, true), None);
        let kept = kept(&mut thinning, (0..16_000).map(|n| n * 625));
        assert!((199..=201).contains(&kept), "{kept} of 10 s at 1 600 a second");
    }

    #[test]
    fn values_that_keep_the_pace_all_stay_though_they_shake() {
        let mut thinning = Thinning::new((Pace::Samples, true), None);
        let shaken = (0..200).map(|n| n * 50_000 + [0, 5_000, -4_000, 2_000][usize::try_from(n % 4).expect("under 4")]);
        assert_eq!(kept(&mut thinning, shaken), 200);
    }

    #[test]
    fn a_few_changes_at_once_all_stay_and_a_flood_does_not() {
        let mut thinning = Thinning::new((Pace::Changes, true), None);
        assert_eq!(kept(&mut thinning, [0, 1_000, 2_000]), 3, "a value that then holds is not lost");
        let kept = kept(&mut thinning, (3..10_000).map(|n| n * 1_000));
        let most = usize::try_from(10_000 / 50 + CHANGES_AT_ONCE_MAX + 1).expect("a small number");
        assert!((195..=most).contains(&kept), "{kept} of 10 s at 1 000 a second");
    }

    #[test]
    fn each_of_all_values_stays() {
        let mut thinning = Thinning::new((Pace::All, false), None);
        assert_eq!(kept(&mut thinning, 0..1_000), 1_000);
    }

    #[test]
    fn a_late_value_takes_its_place_where_there_is_room() {
        let mut thinning = Thinning::new((Pace::Samples, true), None);
        assert_eq!(kept(&mut thinning, [0, 1_000_000, 2_000_000]), 3);
        assert_eq!(kept(&mut thinning, [500_000]), 1);
        assert_eq!(kept(&mut thinning, [510_000]), 0, "one is there already");
        assert_eq!(kept(&mut thinning, [2_000_000]), 0, "the newest once more");
        assert_eq!(kept(&mut thinning, [-1_000]), 0, "before all that is kept");
        assert_eq!(thinning.newest(), Some(Tick(2_000 * MS)));
        thinning.cut();
        assert_eq!(kept(&mut thinning, [1_500_000]), 0, "a gap closed the values before it");
    }

    #[test]
    fn a_late_value_older_than_the_newest_ones_is_dropped() {
        let mut thinning = Thinning::new((Pace::Samples, true), None);
        let count = i64::try_from(RECENT_MAX).expect("a small number") + 2;
        kept(&mut thinning, (0..count).map(|n| n * 1_000_000));
        assert_eq!(kept(&mut thinning, [500_000]), 0);
    }

    #[test]
    fn the_next_writer_waits_for_its_own_time() {
        let mut thinning = Thinning::new((Pace::Samples, true), None);
        assert_eq!(kept(&mut thinning, [0]), 1);
        thinning.taken_over(Millis::new(200));
        assert_eq!(thinning.take(Tick(100 * MS), Millis::new(200)), Verdict::Drop);
        assert_eq!(thinning.take(Tick(200 * MS), Millis::new(200)), Verdict::Keep);
    }
}
