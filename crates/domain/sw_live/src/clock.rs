//! Where the values of a device stand on the session's clock, told by the values themselves.
//!
//! A panel asks its device for no clock. A value never arrives before the device took it, so the one with the shortest
//! way so far says best where the device's time 0 lies. The shortest way of the last [WINDOW] and of the one before it
//! counts, not that of all time: the two clocks drift, and an old shortest way would put later values ever further off.
//!
//! One property's values come in the order they were taken; those of two may not, as each level of a device is observed on
//! its own: after a slow network, seconds of one can come behind the newest of another. So a restart is told property by
//! property.

use crate::LIVE_TRACKS_MAX;
use std::collections::BTreeMap;
use sw_capture::Tick;
use ww_si::{Nanos, Overflow, Prefix, Rounding, Second};

/// How long a shortest way counts at least; it counts at most twice as long.
const WINDOW: Nanos<i64> = Nanos::new(10_000_000_000);
/// How far a device's time may go back before it means a restart: less is a value that comes late.
const BACK_MAX: Nanos<i64> = Nanos::new(1_000_000_000);

/// The shortest way within one stretch of arrivals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shortest {
    /// The arrival the stretch began with.
    since: Tick,
    /// Where the device's time 0 lies by it.
    zero: Tick,
}

/// Where a value stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placed {
    /// On the session's clock.
    pub at: Tick,
    /// The property's time went back: the device started again since the value before.
    pub restarted: bool,
}

/// The clock of one device as one panel's values tell it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Follower {
    now: Option<Shortest>,
    before: Option<Shortest>,
    /// The latest time of each property, of as many as may have a track.
    newest: BTreeMap<String, Nanos<i64>>,
}

impl Follower {
    /// Where the value of the property `name` that the device took at `time` stands, it having arrived at `arrived`: never
    /// after its arrival. `None` for a time past the range of a tick.
    pub(crate) fn place(&mut self, name: &str, time: &Second, arrived: Tick) -> Option<Placed> {
        let time = nanos(time)?;
        let zero = Tick(arrived.0.checked_sub(time.get())?);
        let restarted = self.newest.get(name).is_some_and(|newest| newest.get().saturating_sub(time.get()) > BACK_MAX.get());
        if restarted {
            *self = Self::default();
        }
        if let Some(newest) = self.newest.get_mut(name) {
            *newest = time.max(*newest);
        } else if self.newest.len() < usize::from(LIVE_TRACKS_MAX.get()) {
            self.newest.insert(name.to_owned(), time);
        }
        self.heard(zero, arrived);
        Some(Placed { at: self.on(time)?, restarted })
    }

    /// Where the device's `time` stands; `None` before the first value with a time.
    pub(crate) fn at(&self, time: &Second) -> Option<Tick> {
        self.on(nanos(time)?)
    }

    /// Takes in that a value which arrived at `arrived` puts the device's time 0 at `zero`.
    fn heard(&mut self, zero: Tick, arrived: Tick) {
        let age = |shortest: &Shortest| arrived.0.saturating_sub(shortest.since.0);
        match &mut self.now {
            Some(now) if age(&*now) < WINDOW.get() => now.zero = now.zero.min(zero),
            now => {
                // after a long silence the old way says nothing of the drift since
                self.before = now.filter(|now| age(now) < WINDOW.get().saturating_mul(2));
                *now = Some(Shortest { since: arrived, zero });
            }
        }
    }

    fn on(&self, time: Nanos<i64>) -> Option<Tick> {
        let zero = self.now.into_iter().chain(self.before).map(|shortest| shortest.zero).min()?;
        zero.0.checked_add(time.get()).map(Tick)
    }
}

/// `time` in nanoseconds; `None` past an `i64` of them.
fn nanos(time: &Second) -> Option<Nanos<i64>> {
    time.to_in::<i64>(Prefix::Nano, Rounding::NearestEven, Overflow::Checked).map(Nanos::new)
}

#[cfg(test)]
mod tests {
    use super::{Follower, Placed};
    use sw_capture::Tick;
    use ww_si::Second;

    const MS: i64 = 1_000_000;

    fn place(clock: &mut Follower, time: u32, arrived: i64) -> Placed {
        clock.place("meter.reading", &Second::milli(time), Tick(arrived * MS)).expect("a time in range")
    }

    fn at(ms: i64) -> Placed {
        Placed { at: Tick(ms * MS), restarted: false }
    }

    #[test]
    fn the_shortest_way_says_where_the_values_stand() {
        let mut clock = Follower::default();
        assert_eq!(place(&mut clock, 100, 1_020), at(1_020), "the first stands at its arrival");
        assert_eq!(place(&mut clock, 200, 1_105), at(1_105), "a shorter way");
        assert_eq!(place(&mut clock, 300, 1_290), at(1_205), "a longer way moves nothing");
        assert_eq!(clock.at(&Second::milli(300_u32)), Some(Tick(1_205 * MS)));
    }

    #[test]
    fn a_clock_that_drifts_is_followed() {
        let mut clock = Follower::default();
        // the device's clock is slow: each of its seconds takes 1 001 ms
        for second in 0..60_i64 {
            let time = u32::try_from(second * 1_000).expect("a minute");
            let placed = place(&mut clock, time, second * 1_001);
            let behind = second * 1_001 * MS - placed.at.0;
            assert!((0..=20 * MS).contains(&behind), "{behind} ns behind after {second} s");
        }
    }

    #[test]
    fn a_time_far_back_is_a_restart_and_a_little_back_is_late() {
        let mut clock = Follower::default();
        place(&mut clock, 5_000, 9_000);
        assert_eq!(place(&mut clock, 4_000, 9_010), at(8_000), "1 s back is late");
        let restarted = place(&mut clock, 10, 9_500);
        assert_eq!(restarted, Placed { at: Tick(9_500 * MS), restarted: true });
        assert_eq!(place(&mut clock, 20, 9_510), at(9_510), "it goes on from there");
    }

    #[test]
    fn a_property_behind_another_is_no_restart() {
        let mut clock = Follower::default();
        place(&mut clock, 1_000, 5_000);
        let vbus = clock.place("plug.vbus", &Second::milli(9_000_u32), Tick(13_000 * MS));
        assert_eq!(vbus, Some(at(13_000)));
        assert_eq!(place(&mut clock, 2_000, 13_000), at(6_000), "7 s behind the newest of the other");
        assert!(place(&mut clock, 10, 13_100).restarted, "its own time went back");
    }

    #[test]
    fn no_time_is_known_before_the_first_value() {
        assert_eq!(Follower::default().at(&Second::milli(1_u32)), None);
    }
}
