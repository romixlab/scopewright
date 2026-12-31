//! What a host gives a decoder of lines: changes as columns, and gaps as steps of their own. Never stored.

use crate::level::Levels;
use alloc::vec;
use alloc::vec::Vec;
use ww_api::prelude::*;
use ww_si::Nanos;

/// The type's path in this crate, as the input of a decoder names it.
pub const LINE_BATCH_PATH: &str = "LineBatch";
/// Most changes of one batch.
pub const CHANGES_MAX: usize = 4_096;

/// Longest batch in bytes: three columns of 8 bytes, and what stands before them.
const BATCH_BYTES_MAX: usize = CHANGES_MAX * 24 + 256;

/// When a tick is: tick 0 at `zero`, and `num / den` ns from a tick to the next. A capture has a tick per sample; a
/// simulation one of its own, down to 1 fs (1 / 1 000 000).
#[derive_shrink_wrap(borrowed, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct TimeBase {
    /// Tick 0, from the session's zero.
    pub zero: Nanos<i64>,
    /// The nanoseconds of a tick, over `den`.
    pub num: u64, // spirit-level: allow(exact-units-plain-number) the upper number of a ratio, it counts nothing
    /// What `num` is divided by; 0 is read as 1.
    pub den: u64,
}

impl TimeBase {
    /// When `tick` is, rounded down to 1 ns.
    #[must_use]
    pub fn at(&self, tick: i64) -> Nanos<i64> {
        let after = (i128::from(tick) * i128::from(self.num)).div_euclid(i128::from(self.den.max(1)));
        let at = i128::from(self.zero.get()).saturating_add(after);
        Nanos::new(i64::try_from(at).unwrap_or(if at < 0 { i64::MIN } else { i64::MAX }))
    }

    /// How many whole ticks `time` takes.
    #[must_use]
    // spirit-level: allow(exact-units-plain-number) a place on the time axis of the run, whose length only this type knows
    pub fn ticks(&self, time: Nanos<u64>) -> i64 {
        let ticks = u128::from(time.get()) * u128::from(self.den.max(1)) / u128::from(self.num.max(1));
        i64::try_from(ticks).unwrap_or(i64::MAX)
    }

    /// How long `ticks` take, rounded down to 1 ns; 0 for a negative number.
    #[must_use]
    // spirit-level: allow(exact-units-plain-number) a place on the time axis of the run, whose length only this type knows
    pub fn lasts(&self, ticks: i64) -> Nanos<u64> {
        let ticks = u128::from(ticks.max(0).unsigned_abs());
        Nanos::new(u64::try_from(ticks * u128::from(self.num) / u128::from(self.den.max(1))).unwrap_or(u64::MAX))
    }
}

/// A piece of the joined lines of a decoder, line 0 in bit 0 of each value.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone))]
pub struct LineBatch<'i> {
    /// When its ticks are; the same in every batch of a run.
    pub base: TimeBase,
    /// 1 for each line that is there. One that is missing is unknown all the time.
    pub present: u64,
    /// The ticks from one sample to the next; `None` where the times are exact.
    pub sampled: Option<u64>,
    /// What happened.
    pub step: LineStep<'i>,
}

/// What a batch says. The steps of a run come in order of time.
#[derive_shrink_wrap(borrowed, derive(Debug, Clone), ww_repr = u4)]
pub enum LineStep<'i> {
    /// The levels at a tick, stated and no change: at the begin, and after each gap.
    Level {
        /// The tick.
        at: i64,
        /// 1 for each line that is high.
        value: u64,
        /// 1 for each line whose level is neither 0 nor 1.
        other: u64,
    },
    /// Changes, each tick later than the one before.
    Changes {
        /// When.
        ticks: MaxLen<RefVec<'i, i64>, CHANGES_MAX>,
        /// The levels from then on, one for each tick.
        value: MaxLen<RefVec<'i, u64>, CHANGES_MAX>,
        /// The lines whose level is neither 0 nor 1, one for each tick; `None` when all are.
        other: Option<MaxLen<RefVec<'i, u64>, CHANGES_MAX>>,
    },
    /// Nothing is known from one tick to another: samples were lost. A [LineStep::Level] follows.
    Gap {
        /// The first tick not known.
        from: i64,
        /// The first tick known again.
        to: i64,
    },
    /// The levels hold up to this tick, at which they may change.
    Held {
        /// The tick.
        to: i64,
    },
}

/// The batch with the changes `changes`, or the other step `step` when there are none, as the item of a decoder's input.
///
/// # Panics
///
/// When there are more changes than [CHANGES_MAX].
#[must_use]
pub fn encode((base, present, sampled): (TimeBase, u64, Option<u64>), changes: &[(i64, Levels)], step: Option<LineStep<'_>>) -> Vec<u8> {
    assert!(changes.len() <= CHANGES_MAX, "a batch holds at most {CHANGES_MAX} changes");
    let ticks: Vec<i64> = changes.iter().map(|(at, _)| *at).collect();
    let value: Vec<u64> = changes.iter().map(|(_, levels)| levels.value()).collect();
    let other: Vec<u64> = changes.iter().map(|(_, levels)| levels.unknown()).collect();
    let is_clean = other.iter().all(|other| *other == 0);
    let step = step.unwrap_or_else(|| LineStep::Changes {
        ticks: MaxLen::new_unchecked(RefVec::Slice { slice: &ticks }),
        value: MaxLen::new_unchecked(RefVec::Slice { slice: &value }),
        other: (!is_clean).then(|| MaxLen::new_unchecked(RefVec::Slice { slice: &other })),
    });
    let mut buffer = vec![0; BATCH_BYTES_MAX];
    let batch = LineBatch { base, present, sampled, step };
    batch.to_ww_bytes(&mut buffer).expect("the buffer holds the longest batch").to_vec()
}

/// Longest parameters of a decoder of lines, in bytes.
const PARAMS_MAX: usize = 64;

/// The parameters of a decoder of lines in shrink_wrap bytes, as the decoder takes them.
///
/// # Panics
///
/// When they take more than 64 bytes; the parameters of a decoder have a fixed longest form, which its tests write.
#[must_use]
pub fn encode_params<P: SerializeShrinkWrap>(params: &P) -> Vec<u8> {
    let mut buffer = vec![0; PARAMS_MAX];
    params.to_ww_bytes(&mut buffer).expect("the buffer holds the longest parameters").to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tick_of_a_rate_that_divides_no_nanosecond_does_not_drift() {
        // 48 MHz: a sample each 20.83 ns
        let base = TimeBase { zero: Nanos::new(5), num: 1_000_000_000, den: 48_000_000 };
        assert_eq!(base.at(48_000_000), Nanos::new(1_000_000_005));
        assert_eq!(base.at(1), Nanos::new(25));
        assert_eq!(base.at(-1), Nanos::new(-16));
        assert_eq!(base.lasts(48), Nanos::new(1_000));
        assert_eq!(base.ticks(Nanos::new(1_000)), 48);
    }

    #[test]
    fn a_femtosecond_is_a_tick() {
        let base = TimeBase { zero: Nanos::new(0), num: 1, den: 1_000_000 };
        assert_eq!(base.at(2_500_000), Nanos::new(2));
        assert_eq!(base.at(i64::MAX), Nanos::new(9_223_372_036_854));
    }
}
