//! How much a script that runs without a click may work (SCR-13): a share of one core, averaged, and a longest stretch
//! without a command or a wait.
//!
//! What counts as work is the time between two calls of the script, while its process computes. That is never less than its
//! processor time and needs nothing of the system. What works for it elsewhere, such as an analysis it started, adds its
//! own ([Pace::adds]).

use crate::lock::locked;
use std::sync::Mutex;
use sw_api_types::SessionTime;
use ww_si::Nanos;
use ww_si::exact_units::{Fixed, Range, prefix::Centi, units::Ratio};

/// A share of one core, never none.
pub type Share = Fixed<Ratio, Centi, u8, Range<1, 100>>;

/// How much work is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowance {
    /// The first work, which is free: the script sets its scene up.
    pub free: Nanos<i64>,
    /// The share of one core it may take, averaged over [Self::over].
    pub share: Share,
    /// The time the share is averaged over.
    pub over: Nanos<i64>,
    /// Longest it stays above the share, although it is held.
    pub above_max: Nanos<i64>,
    /// Longest it computes without a command or a wait.
    pub stretch_max: Nanos<i64>,
}

/// What a script does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// It goes on.
    On,
    /// It waits until then.
    Hold(SessionTime),
    /// It ends: it passed a limit, which [Pace::why] names.
    End,
}

#[derive(Debug, Default)]
struct Work {
    /// What is left of the free work.
    free: i64,
    /// The work of late, less what the share made good since.
    level: i64,
    /// When `level` was right.
    seen: Option<i64>,
    /// Since when `level` is above what is allowed.
    above: Option<i64>,
    /// Whether the script computes.
    computes: bool,
    /// How long it computed since its last command or wait.
    stretch: i64,
    why: Option<&'static str>,
}

/// The work of one run against its [Allowance]. It reads no clock: each call says the time.
#[derive(Debug)]
pub struct Pace {
    allowed: Allowance,
    work: Mutex<Work>,
}

impl Pace {
    /// Nothing done yet.
    #[must_use]
    pub fn new(allowed: Allowance) -> Self {
        let work = Work { free: allowed.free.get(), ..Work::default() };
        Self { allowed, work: Mutex::new(work) }
    }

    /// The work that may be there before the script is held.
    fn level_max(&self) -> i64 {
        self.allowed.over.get() / 100 * i64::from(self.allowed.share.get())
    }

    /// Brings `work` to `now`.
    fn settle(&self, work: &mut Work, now: i64) {
        let passed = work.seen.map_or(0, |seen| now.saturating_sub(seen).max(0));
        work.seen = Some(work.seen.map_or(now, |seen| seen.max(now)));
        work.level = work.level.saturating_sub(passed / 100 * i64::from(self.allowed.share.get())).max(0);
        if work.computes {
            work.stretch = work.stretch.saturating_add(passed);
            Self::take(work, passed);
        }
        if work.level > self.level_max() {
            work.above.get_or_insert(now);
        } else {
            work.above = None;
        }
    }

    fn take(work: &mut Work, done: i64) {
        let free = work.free.min(done);
        work.free -= free;
        work.level = work.level.saturating_add(done - free);
    }

    /// The script computes from `now` on.
    pub fn computes(&self, now: SessionTime) {
        let mut work = locked(&self.work);
        self.settle(&mut work, now.raw());
        work.computes = true;
    }

    /// The script is held, or waits for a command or a time, from `now` on. A command or a wait starts its stretch anew, being
    /// held does not (`is_held`).
    pub fn rests(&self, now: SessionTime, is_held: bool) {
        let mut work = locked(&self.work);
        self.settle(&mut work, now.raw());
        work.computes = false;
        if !is_held {
            work.stretch = 0;
        }
    }

    /// Something else worked for the script, for `done` until `now`.
    pub fn adds(&self, done: Nanos<i64>, now: SessionTime) {
        let mut work = locked(&self.work);
        self.settle(&mut work, now.raw());
        Self::take(&mut work, done.get().max(0));
    }

    /// What the script does at `now`.
    pub fn turn(&self, now: SessionTime) -> Turn {
        let mut work = locked(&self.work);
        self.settle(&mut work, now.raw());
        let is_long = |since: i64| now.raw().saturating_sub(since) > self.allowed.above_max.get();
        if work.stretch > self.allowed.stretch_max.get() {
            work.why.get_or_insert("it computed for too long without a command or a wait");
        } else if work.above.is_some_and(is_long) {
            work.why.get_or_insert("it needs more of the processor than it may take");
        }
        if work.why.is_some() {
            return Turn::End;
        }
        let excess = work.level.saturating_sub(self.level_max());
        if excess <= 0 {
            return Turn::On;
        }
        let share = i64::from(self.allowed.share.get());
        let until = now.raw().saturating_add((excess / share + 1).saturating_mul(100));
        Turn::Hold(SessionTime::new(Nanos::new(until)))
    }

    /// The limit it passed; `None` while it keeps to all.
    #[must_use]
    pub fn why(&self) -> Option<&'static str> {
        locked(&self.work).why
    }
}

#[cfg(test)]
mod tests {
    use super::{Allowance, Pace, Share, Turn};
    use sw_api_types::SessionTime;
    use ww_si::Nanos;

    const MS: i64 = 1_000_000;

    /// 10 % over 10 s, the first 3 s free, above it for 30 s at most, 10 s in one stretch.
    fn pace() -> Pace {
        Pace::new(Allowance {
            free: Nanos::new(3_000 * MS),
            share: Share::bounded(10),
            over: Nanos::new(10_000 * MS),
            above_max: Nanos::new(30_000 * MS),
            stretch_max: Nanos::new(10_000 * MS),
        })
    }

    fn at(ms: i64) -> SessionTime {
        SessionTime::new(Nanos::new(ms * MS))
    }

    #[test]
    fn the_first_work_is_free_and_more_is_held_until_the_average_is_right() {
        let pace = pace();
        pace.computes(at(0));
        assert_eq!(pace.turn(at(3_900)), Turn::On, "3 s are free, 900 ms are below 10 % of 10 s");
        let Turn::Hold(until) = pace.turn(at(5_000)) else {
            panic!("2 s are above it")
        };
        pace.rests(at(5_000), true);
        assert!(until.raw() > at(5_000).raw());
        assert_eq!(pace.turn(until), Turn::On, "held long enough");
        assert_eq!(pace.why(), None);
    }

    #[test]
    fn a_script_that_keeps_to_its_share_is_never_held() {
        let pace = pace();
        for second in 0..600 {
            pace.computes(at(second * 1_000));
            pace.rests(at(second * 1_000 + 90), false);
            assert_eq!(pace.turn(at(second * 1_000 + 90)), Turn::On, "after {second} s");
        }
    }

    #[test]
    fn a_stretch_without_a_command_or_a_wait_ends_it_and_being_held_does_not_start_it_anew() {
        let pace = pace();
        pace.computes(at(0));
        pace.rests(at(6_000), true);
        pace.computes(at(100_000));
        assert_ne!(pace.turn(at(103_000)), Turn::End);
        assert_eq!(pace.turn(at(104_100)), Turn::End);
        assert!(pace.why().is_some_and(|why| why.contains("too long")));
    }

    #[test]
    fn a_command_starts_the_stretch_anew() {
        let pace = pace();
        for part in 0..5 {
            pace.computes(at(part * 200_000));
            pace.rests(at(part * 200_000 + 8_000), false);
            assert_ne!(pace.turn(at(part * 200_000 + 8_000)), Turn::End);
        }
    }

    #[test]
    fn work_done_for_it_counts_and_ends_it_when_it_does_not_stop() {
        let pace = pace();
        let mut ended = None;
        for second in 1..120 {
            // an analysis that takes a whole core, while the script itself is held
            pace.adds(Nanos::new(1_000 * MS), at(second * 1_000));
            if pace.turn(at(second * 1_000)) == Turn::End {
                ended = Some(second);
                break;
            }
        }
        assert!(ended.is_some_and(|second| (30..=40).contains(&second)), "{ended:?}");
        assert!(pace.why().is_some_and(|why| why.contains("processor")));
    }
}
