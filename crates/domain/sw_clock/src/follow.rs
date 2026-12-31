//! The drift of a device's clock, followed from one reading to the next.

use crate::DeviceClock;
use eventfull_time::{Tick, Ticks};
use exact_units::{Nanos, Ppb};
use std::collections::VecDeque;

/// Most readings the drift is taken over: with one in ten seconds, those of about five minutes.
const READINGS_MAX: usize = 32;

/// The least time between two readings: one sooner says more of the request than of the drift.
const APART_MIN: Ticks = Ticks(1_000_000_000);

/// The most a device's clock may run off the host's, 1 %: more than an oscillator without a crystal does.
const DRIFT_MAX: Ppb<i64> = Ppb::new(10_000_000);

/// How many times longer than the shortest a request may be under way and its reading still count.
const TRIPS_MAX: i64 = 4;

/// A request under way for this long or less is never too slow.
const TRIP_FAST: Ticks = Ticks(1_000_000);

/// A device's time told at a time of the host.
#[derive(Clone, Copy, Debug)]
struct Reading {
    /// The device's time, counted from its boot as first read.
    counted: Tick,
    host: Tick,
    /// How long the request was under way.
    trip: Ticks,
}

/// Follows how a device's clock drifts from the host's.
///
/// The drift is the slope over the last readings, so what one request's way adds counts little. A reading that took
/// far longer than the others is left out, and a device that started anew is followed anew.
#[derive(Debug)]
pub struct ClockFollower {
    clock: DeviceClock,
    /// The readings the drift is taken over, oldest first.
    readings: VecDeque<Reading>,
    /// How many readings in a row came too slowly: each doubles what counts as slow, so a link that became slow is
    /// followed again.
    slow: u32,
}

impl ClockFollower {
    /// Follows the device's clock from its first reading, `clock`.
    #[must_use]
    pub fn new(clock: DeviceClock) -> Self {
        let first = Reading {
            counted: clock.bend,
            host: clock.followed(clock.bend),
            trip: clock.trip,
        };
        Self { clock, readings: VecDeque::from([first]), slow: 0 }
    }

    /// The clock as last read.
    #[must_use]
    pub fn clock(&self) -> DeviceClock {
        self.clock
    }

    /// Takes a further `reading` of the device's clock, asked for at `sent` and answered at `answered`; gives the
    /// clock from now on. `None` when the reading tells nothing: it came too soon after the last or took too long.
    pub fn read(&mut self, reading: Nanos<u64>, sent: Tick, answered: Tick) -> Option<DeviceClock> {
        let anew = DeviceClock::read(reading, sent, answered)?;
        let since_boot = anew.bend.checked_since(anew.boot)?;
        let new = Reading {
            counted: self.clock.boot.checked_add(since_boot)?,
            host: anew.bend,
            trip: anew.trip,
        };
        if self.readings.back().is_some_and(|last| !goes_on(last, &new)) {
            *self = Self::new(anew);
            return Some(anew);
        }
        if self.readings.back().is_some_and(|last| since(new.host, last.host) < APART_MIN) {
            return None;
        }
        let shortest = self.readings.iter().map(|reading| reading.trip).fold(new.trip, Ticks::min);
        let trip_max = trip_max(shortest, self.slow);
        if new.trip > trip_max {
            self.slow = self.slow.saturating_add(1);
            return None;
        }
        self.slow = 0;
        self.readings.retain(|reading| reading.trip <= trip_max);
        while self.readings.len() >= READINGS_MAX {
            self.readings.pop_front();
        }
        self.readings.push_back(new);
        self.clock = self.bent(&new);
        Some(self.clock)
    }

    /// The clock that goes on from where it is at the reading `new`, and reaches the host's time by the next one.
    fn bent(&self, new: &Reading) -> DeviceClock {
        let now = self.clock.followed(new.counted);
        let slope = self.readings.front().map_or(Ppb::new(0), |oldest| {
            let counted = since(new.counted, oldest.counted);
            drift(Ticks(since(new.host, oldest.host).0.saturating_sub(counted.0)), counted)
        });
        let off = drift(since(new.host, now), since(new.counted, self.clock.bend));
        let after = slope.get().saturating_add(off.get()).clamp(-DRIFT_MAX.get(), DRIFT_MAX.get());
        DeviceClock {
            trip: new.trip,
            off: since(new.host, now),
            bend: new.counted,
            ahead: since(now, new.counted),
            before: self.clock.after,
            after: Ppb::new(after),
            ..self.clock
        }
    }
}

/// Whether `new` can be the same clock running on since `last`: a device that started anew counts from 0 again.
fn goes_on(last: &Reading, new: &Reading) -> bool {
    let (host, counted) = (since(new.host, last.host), since(new.counted, last.counted));
    let apart = host.0.saturating_sub(counted.0).saturating_abs();
    let drifted = part(host, DRIFT_MAX).0.saturating_abs();
    apart <= drifted.saturating_add(last.trip.0).saturating_add(new.trip.0)
}

/// How long a request may be under way when the shortest took `shortest` and `slow` in a row took too long.
fn trip_max(shortest: Ticks, slow: u32) -> Ticks {
    let trip = Ticks(shortest.0.saturating_mul(TRIPS_MAX)).max(TRIP_FAST);
    Ticks(trip.0.saturating_mul(1_i64.checked_shl(slow.min(32)).unwrap_or(i64::MAX)))
}

/// The time from `then` to `at`.
fn since(at: Tick, then: Tick) -> Ticks {
    Ticks(at.0.saturating_sub(then.0))
}

/// The part `drift` of `time`.
pub(crate) fn part(time: Ticks, drift: Ppb<i64>) -> Ticks {
    Ticks(saturated(i128::from(time.0) * i128::from(drift.get()) / 1_000_000_000))
}

/// The drift that makes `apart` out of `time`; none over no time.
fn drift(apart: Ticks, time: Ticks) -> Ppb<i64> {
    let billion = i128::from(apart.0) * 1_000_000_000;
    Ppb::new(billion.checked_div(i128::from(time.0)).map_or(0, saturated))
}

/// `number`, or the end of the range of an `i64` it is past.
fn saturated(number: i128) -> i64 {
    i64::try_from(number).unwrap_or(if number < 0 { i64::MIN } else { i64::MAX })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stamp;
    use exact_units::prefix::Micro;
    use exact_units::{Count, FixedScale as _};

    const SECOND: i64 = 1_000_000_000;

    /// What a clock 50 ppm too fast, started with the host's, tells at `host`.
    fn fast(host: i64) -> i64 {
        host + host / 20_000
    }

    /// The reading of `time`, asked for at `host` and answered `trip` later.
    fn read(follower: &mut ClockFollower, time: i64, host: i64, trip: i64) -> Option<DeviceClock> {
        follower.read(Nanos::new(u64::try_from(time).expect("after the boot")), Tick(host), Tick(host + trip))
    }

    /// A follower of a device that booted with the host.
    fn follower() -> ClockFollower {
        ClockFollower::new(DeviceClock::read(Nanos::new(0), Tick(0), Tick(0)).expect("a time in range"))
    }

    #[test]
    fn a_crystal_that_drifts_is_followed() {
        let mut follower = follower();
        for at in 1..=6 {
            read(&mut follower, fast(at * 10 * SECOND), at * 10 * SECOND, 0).expect("followed");
        }
        for at in [60 * SECOND, 65 * SECOND, 70 * SECOND] {
            let off = follower.clock.followed(Tick(fast(at))).0 - at;
            assert!(off.abs() < 1_000, "off by {off} ns at {at}, where the drift alone makes 3 ms");
        }
    }

    #[test]
    fn times_never_step_back_at_a_reading() {
        let mut follower = follower();
        // Each answer is under way a little longer or shorter than halfway.
        for (at, late) in (1..=20).zip([-300_000, 200_000, 0, 400_000, -100_000].into_iter().cycle()) {
            let host = at * 10 * SECOND;
            let before = follower.clock;
            let after = read(&mut follower, fast(host) + late, host, 900_000).expect("followed");
            let bend = after.bend;
            assert_eq!(after.followed(bend), before.followed(bend), "the clock goes on from where it was");
            let past = Tick(bend.0 - 100);
            let moved = after.followed(past).0 - before.followed(past).0;
            assert!(moved.abs() <= 1, "an item from before the reading stays put, up to rounding");
            assert!(after.followed(Tick(bend.0 + 1_000)) > after.followed(bend));
        }
    }

    #[test]
    fn the_error_is_that_of_the_last_reading() {
        let mut follower = follower();
        let clock = read(&mut follower, 10 * SECOND, 10 * SECOND, 400_000).expect("followed");
        // read halfway through the request, 0.2 ms after the clock without a drift says
        assert_eq!(clock.error(), Ticks(200_000 + 200_000));
        assert_eq!(follower.clock().error(), clock.error());
    }

    #[test]
    fn a_reading_that_took_long_is_left_out_until_all_do() {
        let mut follower = follower();
        read(&mut follower, 10 * SECOND, 10 * SECOND, 200_000).expect("followed");
        let slow = 6_000_000;
        assert_eq!(read(&mut follower, 20 * SECOND, 20 * SECOND, slow), None, "6 ms where 0.2 ms are usual");
        let followed = (3..10).any(|at| read(&mut follower, at * 10 * SECOND, at * 10 * SECOND, slow).is_some());
        assert!(followed, "a link that became slow is followed again");
    }

    #[test]
    fn a_reading_too_soon_tells_nothing() {
        let mut follower = follower();
        assert_eq!(read(&mut follower, 1_000_000, 1_000_000, 0), None);
    }

    #[test]
    fn a_device_that_started_anew_has_another_boot() {
        let mut follower = follower();
        read(&mut follower, 10 * SECOND, 10 * SECOND, 0).expect("followed");
        let anew = read(&mut follower, 2 * SECOND, 20 * SECOND, 0).expect("followed anew");
        assert_eq!(anew.boot(), Tick(18 * SECOND));
        assert_eq!(anew.followed(Tick(19 * SECOND)), Tick(19 * SECOND), "the drift is not known yet");
    }

    #[test]
    fn a_wrapping_stamp_is_placed_after_hours_of_drift() {
        // In an hour the clock is 180 ms ahead, almost three wraps of a u16 of microseconds.
        let mut follower = follower();
        for at in 1..=360 {
            read(&mut follower, fast(at * 10 * SECOND), at * 10 * SECOND, 0).expect("followed");
        }
        let stamp = Stamp::new(Count::new(2), Micro::SCALE).expect("a stamp of microseconds");
        let taken = 3_605 * SECOND;
        let count = u16::try_from(fast(taken) / 1_000 % 65_536).expect("a u16 of microseconds");
        let at = follower.clock.place(&stamp, &count.to_le_bytes(), Tick(taken + 2_000_000)).expect("placed");
        assert!((at.0 - taken).abs() < 2_000, "off by {} ns", at.0 - taken);
    }

    #[test]
    fn a_host_time_is_counted_back() {
        let mut follower = follower();
        for at in 1..=30 {
            read(&mut follower, fast(at * 10 * SECOND), at * 10 * SECOND, 0).expect("followed");
        }
        let host = Tick(304 * SECOND);
        let back = follower.clock.followed(follower.clock.counted(host));
        assert!((back.0 - host.0).abs() <= 2, "{back:?} for {host:?}");
    }
}
