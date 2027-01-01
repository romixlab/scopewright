//! Where the clock of a camera's frames stands on the time of day.

use sw_capture::Tick;
use ww_si::Nanos;

/// Most time a camera takes from the light to the time of its frame, unless somebody measured it: an exposure at 15 frames a
/// second, the readout and a frame of processing.
pub const DELAY_MAX: Nanos<i64> = Nanos::new(100_000_000);

/// The clock of the frames' times set on the time of day, both in nanoseconds.
///
/// A driver stamps frames by the PC's monotonic clock, which runs as the time of day does and starts elsewhere. So the two differ
/// by a constant. It lies between two bounds: the time of day read just before the camera started is no later than that start,
/// and the one read as a frame was there is no earlier than its arrival.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shift {
    /// Added to a frame's time, this gives the time of day.
    by: Nanos<i64>,
    /// How much later the frames may be than the shift says.
    error: Nanos<u64>,
}

impl Shift {
    /// The shift of a stream that was told to start at `start`, the time of day `before` that; its first frame arrived at
    /// `arrival` and was there at `seen` by the time of day. `None` where the numbers cannot be.
    pub fn of((before, start): (Tick, Nanos<u64>), (seen, arrival): (Tick, Nanos<u64>)) -> Option<Self> {
        let least = before.0.checked_sub(i64::try_from(start.get()).ok()?)?;
        let most = seen.0.checked_sub(i64::try_from(arrival.get()).ok()?)?;
        // a time of day that was set back between the two leaves no room: the frames stand by the start then
        let error = u64::try_from(most.checked_sub(least)?).unwrap_or(0);
        Some(Self { by: Nanos::new(least), error: Nanos::new(error) })
    }

    /// `time` of the frames' clock on the time of day; `None` past the years a clock's ticks reach.
    pub fn tick(self, time: Nanos<u64>) -> Option<Tick> {
        i64::try_from(time.get()).ok()?.checked_add(self.by.get()).map(Tick)
    }

    /// How much later than told the frames may be, without the camera's own delay.
    pub fn error(self) -> Nanos<u64> {
        self.error
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_stands_at_the_time_of_day_it_came() {
        // the monotonic clock starts 1 s before the camera, the time of day at 100 s
        let shift = Shift::of((Tick(100_000), Nanos::new(1_000)), (Tick(100_350), Nanos::new(1_300))).expect("sound numbers");
        assert_eq!(shift.tick(Nanos::new(1_300)), Some(Tick(100_300)));
        assert_eq!(shift.error(), Nanos::new(50), "seen 50 ns after its arrival");
    }

    #[test]
    fn a_time_of_day_set_back_keeps_the_start() {
        let shift = Shift::of((Tick(100_000), Nanos::new(1_000)), (Tick(90_000), Nanos::new(1_300))).expect("sound numbers");
        assert_eq!(shift.tick(Nanos::new(1_000)), Some(Tick(100_000)));
        assert_eq!(shift.error(), Nanos::new(0));
    }

    #[test]
    fn numbers_past_a_clock_are_refused() {
        assert_eq!(Shift::of((Tick(0), Nanos::new(u64::MAX)), (Tick(0), Nanos::new(0))), None);
        let shift = Shift::of((Tick(5), Nanos::new(0)), (Tick(5), Nanos::new(0))).expect("sound numbers");
        assert_eq!(shift.tick(Nanos::new(u64::MAX)), None);
    }
}
