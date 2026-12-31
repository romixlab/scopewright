//! Device time mapped onto the host clock, so tracks of several devices align.
//!
//! A device counts time since its boot and stamps what it captures with that count, mostly in a storage so narrow
//! that it wraps. [DeviceClock] tells where the device's zero lies on the host clock, from one reading of the device's
//! clock; [Stamp] tells how the stamps of a stream count. Together they place an item: the stamp's full time is the one
//! closest to the moment the item arrived.
//!
//! The device's crystal drifts from the host's by some tens of ppm, milliseconds in a minute. [ClockFollower] takes
//! further readings and gives the [DeviceClock] that follows the drift. Its times never step back: what the last clock
//! was off by goes away over the time to the next reading.

mod follow;

pub use follow::ClockFollower;

use eventfull_time::{Tick, Ticks};
use exact_units::units::{Byte, Cycle};
use exact_units::{Count, Magnitude, Nanos, Ppb, Ratio64, Rounding};

/// Steps of a device's clock.
type Steps = Count<Cycle, i64>;

/// Where a device's boot lies on the host clock, whose tick is a nanosecond, and how the device's clock drifts from it.
///
/// A time of the device is *counted* on the host clock by adding it to the boot, as if the device's clock never
/// drifted; [Self::followed] takes the drift out of a counted time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceClock {
    boot: Tick,
    /// How long the request for the last reading was under way: the reading is off by half of it at most.
    trip: Ticks,
    /// How far the clock was from the last reading as it came: its times reach the reading by the next one.
    off: Ticks,
    /// The counted time of the last reading: the drift is `before` up to it and `after` from it on.
    bend: Tick,
    /// How far the host clock is ahead of the counted time at `bend`.
    ahead: Ticks,
    before: Ppb<i64>,
    after: Ppb<i64>,
}

impl DeviceClock {
    /// The clock of a device that answered with `reading`, the time since its boot, to a request sent at `sent` and
    /// answered at `answered`: it read its clock halfway between. `None` for a reading past the host clock's range.
    pub fn read(reading: Nanos<u64>, sent: Tick, answered: Tick) -> Option<Self> {
        let trip = answered.checked_since(sent)?;
        let halfway = sent.0.checked_add(trip.0 / 2)?;
        let boot = halfway.checked_sub(i64::try_from(reading.get()).ok()?)?;
        Some(Self {
            boot: Tick(boot),
            trip,
            off: Ticks(0),
            bend: Tick(halfway),
            ahead: Ticks(0),
            before: Ppb::new(0),
            after: Ppb::new(0),
        })
    }

    /// Where the device booted on the host clock: the counted time of its time 0.
    #[must_use]
    pub fn boot(&self) -> Tick {
        self.boot
    }

    /// How far a host time it gives may be off: half the way of its last reading, and what it was off by then. How the
    /// device's clock drifts is known from the second reading on, so the time since the first one adds some tens of
    /// microseconds a second that are not in it.
    #[must_use]
    pub fn error(&self) -> Ticks {
        // half a way of an odd length is rounded up
        let way = self.trip.0 / 2 + self.trip.0 % 2;
        Ticks(way.saturating_add(self.off.0.saturating_abs()))
    }

    /// The host time of the `counted` time, with the drift taken out.
    #[must_use]
    pub fn followed(&self, counted: Tick) -> Tick {
        Tick(counted.0.saturating_add(self.ahead_at(counted).0))
    }

    /// The counted time of the `host` time: what [Self::followed] turns into `host`, to the nanosecond or so.
    #[must_use]
    pub fn counted(&self, host: Tick) -> Tick {
        // The clocks are milliseconds apart, so the drift taken at the wrong one of the two times is off by nanoseconds.
        let near = Tick(host.0.saturating_sub(self.ahead_at(host).0));
        Tick(host.0.saturating_sub(self.ahead_at(near).0))
    }

    /// How far the host clock is ahead of the `counted` time.
    fn ahead_at(&self, counted: Tick) -> Ticks {
        let since = Ticks(counted.0.saturating_sub(self.bend.0));
        let drift = if since.0 < 0 { self.before } else { self.after };
        Ticks(self.ahead.0.saturating_add(follow::part(since, drift).0))
    }

    /// When on the host clock the item was taken that starts with `stamp` and arrived at `arrived`. A stamp that wraps
    /// is right as long as the item arrived less than half a wrap from when it was taken. `None` for an item shorter
    /// than its stamp, or a time past the host clock's range.
    pub fn place(&self, stamp: &Stamp, item: &[u8], arrived: Tick) -> Option<Tick> {
        let low = stamp.read(item)?;
        let expected = stamp.steps_in(Nanos::new(self.counted(arrived).checked_since(self.boot)?.0))?;
        let full = match stamp.wrap() {
            Some(wrap) => closest(low, expected, wrap)?,
            None => low,
        };
        Some(self.followed(self.boot.checked_add(Ticks(stamp.time_of(full)?.get()))?))
    }
}

/// How the stamps of a stream count: an unsigned integer at the start of each item, little-endian, of a fixed step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    size: Count<Byte, u8>,
    /// Nanoseconds a step.
    step: Ratio64,
}

impl Stamp {
    /// Stamps of `size`, at most 8 bytes, each step `step` seconds long. `None` for a wider one, or a step that is no
    /// fraction.
    pub fn new(size: Count<Byte, u8>, step: Magnitude) -> Option<Self> {
        let fits = (1..=8).contains(&size.get());
        let step = Ratio64::of_magnitude(&step.checked_mul(Magnitude::pow10(9)).ok()?)?;
        fits.then_some(Self { size, step })
    }

    /// The time from the stamps' zero that the stamp at the start of `item` counts, as it is: a stamp that wraps is
    /// not unwrapped. `None` for an item shorter than its stamp, or a time past an `i64` of nanoseconds.
    pub fn count_of(&self, item: &[u8]) -> Option<Nanos<i64>> {
        self.time_of(self.read(item)?)
    }

    /// The steps at the start of `item`.
    fn read(&self, item: &[u8]) -> Option<Steps> {
        let bytes = item.get(..usize::from(self.size.get()))?;
        let steps = bytes.iter().rev().fold(0, |steps: u64, byte| steps << 8 | u64::from(*byte));
        i64::try_from(steps).ok().map(Steps::new)
    }

    /// The steps after which the stamps start again; `None` for 8 bytes, which outlast the device.
    fn wrap(&self) -> Option<Steps> {
        (self.size.get() < 8).then(|| Steps::new(1 << (u32::from(self.size.get()) * u8::BITS)))
    }

    /// The whole steps in `time`.
    fn steps_in(&self, time: Nanos<i64>) -> Option<Steps> {
        self.step.recip().apply_rounded(time.get(), Rounding::Floor).map(Steps::new)
    }

    /// How long `steps` take.
    fn time_of(&self, steps: Steps) -> Option<Nanos<i64>> {
        self.step.apply_rounded(steps.get(), Rounding::Floor).map(Nanos::new)
    }
}

/// The steps that are `low` modulo `wrap` and closest to `expected`, never before the device's boot. `None` past the
/// range of the steps.
fn closest(low: Steps, expected: Steps, wrap: Steps) -> Option<Steps> {
    let behind = Steps::new(expected.checked_sub(low)?.get().rem_euclid(wrap.get()));
    let before = expected.checked_sub(behind)?;
    let ahead = wrap.checked_sub(behind)?;
    let nearest = if behind > ahead { before.checked_add(wrap)? } else { before };
    Some(nearest.max(low))
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_units::FixedScale as _;
    use exact_units::prefix::Micro;

    const SECOND: i64 = 1_000_000_000;

    /// Microseconds in `size` bytes.
    fn micros(size: u8) -> Stamp {
        Stamp::new(Count::new(size), Micro::SCALE).expect("a stamp of microseconds")
    }

    /// A device that booted at `boot` on the host clock.
    fn booted(boot: i64) -> DeviceClock {
        DeviceClock::read(Nanos::new(0), Tick(boot), Tick(boot)).expect("a time in range")
    }

    #[test]
    fn the_reading_stands_halfway_through_the_request() {
        let clock = DeviceClock::read(Nanos::new(3_000), Tick(10_000), Tick(14_000));
        assert_eq!(clock.map(|clock| clock.boot()), Some(Tick(9_000)));
        assert_eq!(DeviceClock::read(Nanos::new(u64::MAX), Tick(0), Tick(0)), None, "past the host clock's range");
    }

    #[test]
    fn a_reading_is_off_by_half_its_way_at_most() {
        let error = |answered| DeviceClock::read(Nanos::new(3_000), Tick(10_000), Tick(answered)).map(|clock| clock.error());
        assert_eq!(error(14_000), Some(Ticks(2_000)));
        assert_eq!(error(14_001), Some(Ticks(2_001)), "never told smaller than it is");
        assert_eq!(error(10_000), Some(Ticks(0)));
    }

    #[test]
    fn a_stamp_is_placed_on_the_host_clock() {
        let item = [7_u32.to_le_bytes().as_slice(), &[0xff]].concat();
        assert_eq!(booted(1_000).place(&micros(4), &item, Tick(60_000)), Some(Tick(8_000)));
        assert_eq!(booted(1_000).place(&micros(4), &item[..3], Tick(60_000)), None, "shorter than its stamp");
    }

    #[test]
    fn a_stamp_that_wrapped_is_the_one_closest_to_its_arrival() {
        // A u16 of microseconds starts again every 65.536 ms.
        let late = 10 * SECOND;
        for lag in [0, 2_000, 30_000_000, -30_000_000] {
            let taken = late - lag;
            let count = u16::try_from(taken / 1_000 % 65_536).expect("a u16 of microseconds");
            let placed = booted(0).place(&micros(2), &count.to_le_bytes(), Tick(late));
            assert_eq!(placed, Some(Tick(taken)), "taken {lag} ns before it arrived");
        }
    }

    #[test]
    fn a_stamp_is_never_before_the_boot() {
        // Taken 60 ms after the boot by the count, yet it arrives at 1 ms: the clock was read a little off.
        let count = 60_000_u16.to_le_bytes();
        assert_eq!(booted(0).place(&micros(2), &count, Tick(1_000_000)), Some(Tick(60_000_000)));
    }

    #[test]
    fn a_full_stamp_needs_no_arrival() {
        let item = 5_u64.to_le_bytes();
        assert_eq!(booted(0).place(&micros(8), &item, Tick(i64::MAX)), Some(Tick(5_000)));
        assert_eq!(booted(0).place(&micros(8), &u64::MAX.to_le_bytes(), Tick(0)), None, "past the host clock's range");
    }

    #[test]
    fn a_full_count_is_read_as_it_is() {
        let item = [3_000_u64.to_le_bytes().as_slice(), &[0xff]].concat();
        assert_eq!(micros(8).count_of(&item), Some(Nanos::new(3_000_000)));
        assert_eq!(micros(8).count_of(&item[..7]), None, "shorter than its stamp");
    }

    #[test]
    fn a_step_may_be_a_fraction_of_a_nanosecond() {
        // A 32768 Hz crystal: 30517.578125 ns a step.
        let step = Magnitude::ratio(1, 32_768);
        let stamp = Stamp::new(Count::new(4), step).expect("a fraction");
        assert_eq!(booted(0).place(&stamp, &32_768_u32.to_le_bytes(), Tick(SECOND)), Some(Tick(SECOND)));
        assert_eq!(Stamp::new(Count::new(9), Magnitude::ONE), None, "wider than 8 bytes");
        assert_eq!(Stamp::new(Count::new(4), Magnitude::PI), None, "no fraction");
    }
}
