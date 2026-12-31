//! When each byte of a received chunk arrived, as `ww_uart` defines it: spread evenly from the first byte to the last
//! when the device measured the last one, a character time apart when it didn't. A tick of the host clock is a
//! nanosecond.

use sw_capture::Tick;
use ww_si::units::Byte;
use ww_si::{Count, Index, Nanos, Overflow, Prefix, Rounding};
use ww_uart::UartConfig;

/// The time one character takes on the line, `frame_len / baud`; `None` for a setting this version doesn't know or a
/// baud rate of 0.
#[must_use]
pub fn char_time(config: &UartConfig) -> Option<Nanos<i64>> {
    let frame = config.frame_len()?;
    let rate = config.baud_rate.to_in::<i64>(Prefix::Unit, Rounding::NearestEven, Overflow::Checked)?;
    let time = Nanos::new(i64::from(frame.get()).checked_mul(1_000_000_000)?.checked_div(rate)?);
    (time.get() > 0).then_some(time)
}

/// The times of the bytes of one chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkTimes {
    first: Tick,
    step: Step,
    len: Count<Byte, u32>,
}

/// How far apart the bytes of a chunk are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Spread evenly to the last byte, which arrived this long after the first.
    Spread(Nanos<i64>),
    /// One character time each.
    Char(Nanos<i64>),
}

impl ChunkTimes {
    /// The chunk of `len` bytes whose first byte arrived at `first` and its last at `end`, when the device measured
    /// it; else its bytes are `char_time` apart.
    #[must_use]
    pub fn new(first: Tick, end: Option<Tick>, len: Count<Byte, u32>, char_time: Nanos<i64>) -> Self {
        let step = match end.and_then(|end| end.0.checked_sub(first.0)) {
            Some(spread) if spread >= 0 => Step::Spread(Nanos::new(spread)),
            _ => Step::Char(char_time),
        };
        Self { first, step, len }
    }

    /// When byte `nth` arrived (the end of its stop bit); `None` past the chunk or past the clock.
    #[must_use]
    pub fn of(&self, nth: Index<Byte, u32>) -> Option<Tick> {
        // from the first byte to the last
        let gaps = self.len.checked_sub(Count::new(1))?;
        if nth.offset() > gaps {
            return None;
        }
        let nth = i64::from(nth.get());
        let offset = match self.step {
            Step::Spread(_) if gaps.get() == 0 => 0,
            Step::Spread(spread) => spread.get().checked_mul(nth)?.checked_div(i64::from(gaps.get()))?,
            Step::Char(each) => each.get().checked_mul(nth)?,
        };
        Some(Tick(self.first.0.checked_add(offset)?))
    }

    /// When the last byte arrived.
    #[must_use]
    pub fn last(&self) -> Option<Tick> {
        self.of(Index::new(self.len.get().checked_sub(1)?))
    }
}

#[cfg(test)]
mod tests {
    use super::{ChunkTimes, char_time};
    use crate::line::default_config;
    use sw_capture::Tick;
    use ww_si::{Baud, Count, Index, Nanos};
    use ww_uart::Parity;

    #[test]
    fn char_times() {
        let config = default_config();
        assert_eq!(char_time(&config), Some(Nanos::new(86_805)), "10 bits at 115 200 Bd");
        let slow = ww_uart::UartConfig { baud_rate: Baud::base(9_600u32), parity: Parity::Even, ..config };
        assert_eq!(char_time(&slow), Some(Nanos::new(1_145_833)), "11 bits at 9 600 Bd");
        let none = ww_uart::UartConfig { baud_rate: Baud::base(0u32), ..default_config() };
        assert_eq!(char_time(&none), None);
    }

    #[test]
    fn spread_and_char_steps() {
        let measured = ChunkTimes::new(Tick(1_000), Some(Tick(1_300)), Count::new(4), Nanos::new(50));
        let times: Vec<_> = (0..5).map(|nth| measured.of(Index::new(nth))).collect();
        assert_eq!(times, [Some(Tick(1_000)), Some(Tick(1_100)), Some(Tick(1_200)), Some(Tick(1_300)), None]);
        let counted = ChunkTimes::new(Tick(1_000), None, Count::new(3), Nanos::new(50));
        assert_eq!(counted.last(), Some(Tick(1_100)));
        let single = ChunkTimes::new(Tick(7), Some(Tick(7)), Count::new(1), Nanos::new(50));
        assert_eq!(single.last(), Some(Tick(7)));
        let backwards = ChunkTimes::new(Tick(1_000), Some(Tick(900)), Count::new(2), Nanos::new(50));
        assert_eq!(backwards.last(), Some(Tick(1_050)), "an end before the start is not used");
    }
}
