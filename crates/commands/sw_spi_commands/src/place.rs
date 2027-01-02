//! When a frame began and ended, on the session's clock.
//!
//! The device tells both on its own clock: the begin in the head of the frame, which the client counts on across wraps
//! from the first time it saw, and the end in the frame, as narrow as the device sends it. The end is counted from the
//! begin. The first frame of each session of the stream fixes where the device's time 0 lies: at its boot where its clock
//! was read and the frame then ends near its arrival, else so that the frame ends as it arrives.

use sw_capture::Tick;
use sw_clock::DeviceClock;
use ww_si::{Nanos, Overflow, Prefix, Rounding, Second, Unwrapper};

/// How far from its arrival a frame may end on the device's clock and still be placed by it: further off, the device
/// rebooted, or its time is not the clock's.
const ARRIVAL_SKEW_MAX: Nanos<i64> = Nanos::new(1_000_000_000);
/// Longest frame whose end is believed: an end further off, or before the begin, is taken for the begin.
const LASTS_MAX: Nanos<i64> = Nanos::new(3_600_000_000_000);

/// Where a frame stands on the session's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    /// Chip select was asserted.
    pub(crate) start: Tick,
    /// Chip select was released; never before `start`.
    pub(crate) end: Tick,
}

/// Places the frames of one stream.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Places {
    /// The host tick of the device's time 0 in this session of the stream; `None` until its first frame.
    zero: Option<Tick>,
    /// Where the last frame began: the frames come in the order of the bus, so none begins before it.
    last: Option<Tick>,
}

impl Places {
    /// The stream is in a new session, or the device's clock restarted: the next frame fixes the zero again.
    pub(crate) fn restart(&mut self) {
        self.zero = None;
    }

    /// Where the frame from `head` to `end` stands that arrived at `arrived`, by the device's clock `device` where it was
    /// read. One without a usable time stands at its arrival.
    pub(crate) fn place(&mut self, device: Option<DeviceClock>, (head, end): (Option<&Second>, &Second), arrived: Tick) -> Placed {
        let by_device = head.and_then(|head| self.by_device(device, (head, end), arrived));
        let Placed { start, end } = by_device.unwrap_or(Placed { start: arrived, end: arrived });
        let start = self.last.map_or(start, |last| start.max(last));
        self.last = Some(start);
        Placed { start, end: end.max(start) }
    }

    fn by_device(&mut self, device: Option<DeviceClock>, (head, end): (&Second, &Second), arrived: Tick) -> Option<Placed> {
        let since = nanos(head)?;
        let until = since.get().checked_add(lasts(head, end).get())?;
        // without the drift, as the device counts; it is put back at the end
        let arrived = device.map_or(arrived, |clock| clock.counted(arrived));
        let zero = match self.zero {
            Some(zero) => zero,
            None => {
                let zero = zero_for(device, until, arrived)?;
                *self.zero.insert(zero)
            }
        };
        let on_host = |time: i64| {
            let counted = Tick(zero.0.checked_add(time)?);
            Some(device.map_or(counted, |clock| clock.followed(counted)))
        };
        Some(Placed { start: on_host(since.get())?, end: on_host(until)? })
    }
}

/// The zero that places the device's time `until`, in nanoseconds, near `arrived`.
fn zero_for(device: Option<DeviceClock>, until: i64, arrived: Tick) -> Option<Tick> {
    let is_near = |boot: &Tick| {
        let at = boot.0.checked_add(until);
        let off = at.and_then(|at| arrived.0.checked_sub(at));
        off.is_some_and(|off| off.unsigned_abs() <= ARRIVAL_SKEW_MAX.get().unsigned_abs())
    };
    let boot = device.map(|clock| clock.boot()).filter(is_near);
    boot.or_else(|| arrived.0.checked_sub(until).map(Tick))
}

/// How long a frame lasts from `head` to `end`, the full time closest to `head` that `end` can stand for; 0 for an end that
/// cannot be.
fn lasts(head: &Second, end: &Second) -> Nanos<i64> {
    // spirit-level: allow(panic-in-library) `Unwrapper::unwrap` counts a time on across its wraps and returns a `Result`
    let full = Unwrapper::new(*head).and_then(|mut times| times.unwrap(*end)).ok();
    let lasts = full.and_then(|full| nanos(&full)?.get().checked_sub(nanos(head)?.get()));
    Nanos::new(lasts.filter(|lasts| (0..=LASTS_MAX.get()).contains(lasts)).unwrap_or(0))
}

/// `time` in nanoseconds; `None` past an `i64` of them.
fn nanos(time: &Second) -> Option<Nanos<i64>> {
    time.to_in::<i64>(Prefix::Nano, Rounding::NearestEven, Overflow::Checked).map(Nanos::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device that booted at `boot` on the host clock.
    fn booted(boot: i64) -> Option<DeviceClock> {
        DeviceClock::read(Nanos::new(0), Tick(boot), Tick(boot))
    }

    fn micros(places: &mut Places, device: Option<DeviceClock>, (head, end): (u32, u32), arrived: i64) -> (i64, i64) {
        let (head, end) = (Second::micro(head), Second::micro(end));
        let placed = places.place(device, (Some(&head), &end), Tick(arrived));
        (placed.start.0, placed.end.0)
    }

    #[test]
    fn both_ends_are_placed_by_the_device_clock() {
        let mut places = Places::default();
        assert_eq!(micros(&mut places, booted(1_000), (7, 9), 20_000), (8_000, 10_000));
        assert_eq!(micros(&mut places, booted(1_000), (20, 21), 900_000), (21_000, 22_000), "the zero holds");
    }

    #[test]
    fn without_a_clock_the_first_frame_ends_as_it_arrives() {
        let mut places = Places::default();
        assert_eq!(micros(&mut places, None, (7, 9), 20_000), (18_000, 20_000));
        assert_eq!(micros(&mut places, None, (17, 20), 50_000), (28_000, 31_000), "10 µs later on the device");
        let later = 5_000_000_000;
        let mut rebooted = Places::default();
        assert_eq!(micros(&mut rebooted, booted(1_000), (7, 9), later), (later - 2_000, later), "5 s off the clock's");
    }

    #[test]
    fn an_end_past_a_wrap_is_counted_from_the_begin() {
        let head = Second::micro((1_u64 << 32) - 2);
        let placed = Places::default().place(None, (Some(&head), &Second::micro(3_u32)), Tick(20_000));
        assert_eq!(placed, Placed { start: Tick(15_000), end: Tick(20_000) });
    }

    #[test]
    fn an_end_before_the_begin_or_far_off_makes_no_span() {
        for end in [Second::micro(6_u64), Second::micro(u64::MAX), Second::base(1.0_f32)] {
            let placed = Places::default().place(None, (Some(&Second::micro(7_u32)), &end), Tick(20_000));
            assert_eq!(placed, Placed { start: Tick(20_000), end: Tick(20_000) }, "{end:?}");
        }
    }

    #[test]
    fn frames_keep_their_order_when_the_clock_restarts() {
        let mut places = Places::default();
        assert_eq!(micros(&mut places, booted(1_000), (50, 51), 60_000).0, 51_000);
        places.restart();
        assert_eq!(micros(&mut places, booted(1_000), (7, 9), 60_000), (51_000, 51_000));
        let placed = places.place(None, (None, &Second::micro(9_u32)), Tick(70_000));
        assert_eq!(placed, Placed { start: Tick(70_000), end: Tick(70_000) }, "a frame without a time");
    }
}
