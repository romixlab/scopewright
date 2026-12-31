//! The program's clock: it counts on evenly, whatever happens to the clock of the PC.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sw_api_types::WallTime;
use ww_si::Nanos;

/// How far the PC's clock may drift from this one before a date is read by it anew: it was set, or the PC slept.
const DRIFT_MAX: Nanos<i64> = Nanos::new(1_000_000);

/// Counts from the moment it was made. A time on it is a [Nanos] since then.
#[derive(Debug)]
pub(crate) struct Clock {
    zero: Instant,
    /// The UTC of `zero`, as the PC's clock has it.
    wall_zero: Mutex<Nanos<i64>>,
}

impl Clock {
    pub(crate) fn new() -> Self {
        Self {
            zero: Instant::now(),
            wall_zero: Mutex::new(wall()),
        }
    }

    /// The time now.
    pub(crate) fn now(&self) -> Nanos<i64> {
        nanos(self.zero.elapsed())
    }

    /// The time of the date `at`. Dates less than [DRIFT_MAX] apart keep their distance to the nanosecond.
    pub(crate) fn of_date(&self, at: WallTime) -> Nanos<i64> {
        let zero = wall().get().saturating_sub(self.now().get());
        let mut held = self.wall_zero.lock().unwrap_or_else(PoisonError::into_inner);
        if zero.saturating_sub(held.get()).saturating_abs() > DRIFT_MAX.get() {
            *held = Nanos::new(zero);
        }
        Nanos::new(at.raw().saturating_sub(held.get()))
    }
}

/// The PC's UTC now, since 1970.
fn wall() -> Nanos<i64> {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(since) => nanos(since),
        Err(before) => Nanos::new(-nanos(before.duration()).get()),
    }
}

/// `duration`, at most the 292 years an i64 holds.
fn nanos(duration: Duration) -> Nanos<i64> {
    Nanos::new(i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::{Clock, wall};
    use sw_api_types::WallTime;
    use ww_si::Nanos;

    #[test]
    fn dates_keep_their_distance() {
        let clock = Clock::new();
        let first = wall();
        let second = Nanos::new(first.get() + 1_500);
        let between = clock.of_date(WallTime::new(second)).get() - clock.of_date(WallTime::new(first)).get();
        assert_eq!(between, 1_500);
    }
}
