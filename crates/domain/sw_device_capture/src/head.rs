//! The head time of a counted or reliable stream's items: the device time of an item's first unit, placed on the host
//! clock.
//!
//! The client unwraps a narrow head time into a count that goes on across wraps, but it starts that count from the first
//! time it sees, not from the device's boot. So the first timed item of each session of the stream fixes where the
//! device's time 0 lies: at the device's boot where its clock was read and the item then stands near its arrival, else
//! so that the item stands at its arrival. Every later item of the session stands at that zero plus its time.

use eventfull_time::Tick;
use sw_clock::DeviceClock;
use ww_si::{Nanos, Overflow, Prefix, Rounding, Second};

/// How far from its arrival an item may stand on the device's clock and still be placed by it: further off, the
/// device rebooted or its time is not the clock's, and the item stands at its arrival.
pub(crate) const ARRIVAL_SKEW_MAX: Nanos<i64> = Nanos::new(1_000_000_000);

/// Places head times on the host clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HeadClock {
    /// The device's clock, when it was read.
    device: Option<DeviceClock>,
    /// The host tick of the head times' 0 in this session; `None` until its first timed item.
    zero: Option<Tick>,
}

impl HeadClock {
    /// Head times of a device whose clock reads `device`, if it was read.
    pub(crate) fn new(device: Option<DeviceClock>) -> Self {
        Self { device, zero: None }
    }

    /// The stream is in a new session, or the device's clock restarted: the next timed item fixes the zero again.
    pub(crate) fn restart(&mut self) {
        self.zero = None;
    }

    /// Whether the items of this session stand by the device's clock as it was read, not by when the first one arrived.
    pub(crate) fn is_on_device(&self) -> bool {
        self.device.is_some_and(|device| self.zero == Some(device.boot()))
    }

    /// Where the item whose first unit the device took at `head` stands, it having arrived at `arrived`; `None` for
    /// a head time that is no whole number of nanoseconds in range.
    pub(crate) fn place(&mut self, head: &Second, arrived: Tick) -> Option<Tick> {
        let since = nanos(head)?;
        let zero = match self.zero {
            Some(zero) => zero,
            None => {
                let zero = self.zero_for(since, arrived)?;
                self.zero = Some(zero);
                zero
            }
        };
        Some(Tick(zero.0.checked_add(since.get())?))
    }

    /// The zero that places the time `since` near `arrived`.
    fn zero_for(&self, since: Nanos<i64>, arrived: Tick) -> Option<Tick> {
        let boot = self.device.map(|device| device.boot());
        let near = |zero: &Tick| {
            let at = zero.0.checked_add(since.get());
            at.and_then(|at| arrived.0.checked_sub(at)).is_some_and(|off| off.abs() <= ARRIVAL_SKEW_MAX.get())
        };
        match boot.filter(near) {
            Some(boot) => Some(boot),
            None => Some(Tick(arrived.0.checked_sub(since.get())?)),
        }
    }
}

/// `time` in nanoseconds; `None` past an `i64` of them.
pub(crate) fn nanos(time: &Second) -> Option<Nanos<i64>> {
    time.to_in::<i64>(Prefix::Nano, Rounding::NearestEven, Overflow::Checked).map(Nanos::new)
}

#[cfg(test)]
mod tests {
    use super::{HeadClock, Tick};
    use sw_clock::DeviceClock;
    use ww_si::{Nanos, Second};

    /// A device that booted at `boot` on the host clock.
    fn booted(boot: i64) -> Option<DeviceClock> {
        let since = u64::try_from(20_000 - boot).expect("a boot before 20 µs");
        DeviceClock::read(Nanos::new(since), Tick(20_000), Tick(20_000))
    }

    #[test]
    fn the_device_clock_places_items_that_arrive_near_their_time() {
        let mut head = HeadClock::new(booted(1_000));
        assert!(!head.is_on_device(), "no item yet");
        assert_eq!(head.place(&Second::micro(7_u32), Tick(9_000)), Some(Tick(8_000)));
        assert!(head.is_on_device());
        assert_eq!(head.place(&Second::micro(9_u32), Tick(50_000)), Some(Tick(10_000)), "the zero holds");
    }

    #[test]
    fn without_a_clock_or_far_off_it_the_first_item_stands_at_its_arrival() {
        let mut head = HeadClock::new(None);
        assert_eq!(head.place(&Second::micro(7_u32), Tick(9_000)), Some(Tick(9_000)));
        assert_eq!(head.place(&Second::micro(10_u32), Tick(30_000)), Some(Tick(12_000)));

        let mut rebooted = HeadClock::new(booted(1_000));
        let later = 5_000_000_000;
        assert_eq!(rebooted.place(&Second::micro(7_u32), Tick(later)), Some(Tick(later)), "5 s off the clock's");
        assert!(!rebooted.is_on_device());
        rebooted.restart();
        assert_eq!(
            rebooted.place(&Second::micro(7_u32), Tick(9_000)),
            Some(Tick(8_000)),
            "a new session fixes it again"
        );
    }
}
