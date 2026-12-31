//! Samples at a fixed rate: when each is taken, and how they are cut into calls.

use crate::{LogError, Samples};
use core::num::NonZeroU16;
use sw_capture_api::{MADE_CHANNELS_MAX, MADE_NUMBERS_MAX, MADE_PERIOD_MAX, MADE_PERIOD_MIN};
use ww_si::units::{Hertz, Sample};
use ww_si::{Count, Nanos, Quantity};

/// Nanoseconds a second.
const SECOND: f64 = 1e9;

/// How far the samples of a name may fall behind the clock before the next block without a time leaves a gap.
const BEHIND_MAX: Nanos<i64> = Nanos::new(1_000_000_000);

/// The pace of a track, which never changes.
#[derive(Clone, Debug)]
pub(crate) struct Pace {
    pub(crate) rate: Quantity<Hertz>,
    pub(crate) channels: NonZeroU16,
}

impl Pace {
    /// The pace of `samples` for the track `name`.
    pub(crate) fn of(name: &str, samples: &Samples) -> Result<Self, LogError> {
        let period = Nanos::<f64>::bounded(SECOND / samples.rate.to_f64());
        // NaN is in no range
        let is_pace = (float(MADE_PERIOD_MIN)..=float(MADE_PERIOD_MAX)).contains(&period);
        if !is_pace {
            return Err(LogError::Rate(name.to_owned()));
        }
        let channels = samples.channels;
        if channels.get() > MADE_CHANNELS_MAX || !samples.values.len().is_multiple_of(channels.get().into()) {
            return Err(LogError::Channels(name.to_owned()));
        }
        Ok(Self { rate: samples.rate.clone(), channels })
    }

    /// Refuses samples of the pace `other` for the track `name`.
    pub(crate) fn takes(&self, name: &str, other: &Self) -> Result<(), LogError> {
        if self.channels != other.channels {
            return Err(LogError::Channels(name.to_owned()));
        }
        // the same number told twice, not two computed ones
        #[expect(clippy::float_cmp, reason = "a rate is told again as it was, never computed anew here")]
        let same = self.rate.to_f64() == other.rate.to_f64();
        if same { Ok(()) } else { Err(LogError::Rate(name.to_owned())) }
    }

    /// How long `count` samples take.
    fn length(&self, count: Count<Sample, u64>) -> Nanos<i64> {
        #[expect(clippy::cast_precision_loss, reason = "2^53 samples are 104 days at 1 GHz")]
        let length = count.get() as f64 * SECOND / self.rate.to_f64();
        #[expect(clippy::cast_possible_truncation, reason = "a cast of a float stops at the ends of i64")]
        Nanos::new(length.floor() as i64)
    }

    /// Half the time from one sample to the next: a time given closer than that to where the samples go on means that place.
    fn slack(&self) -> Nanos<i64> {
        Nanos::new(self.length(Count::new(1)).get() / 2)
    }
}

/// `limit` as a period is computed: in floats.
fn float(limit: Nanos<u64>) -> Nanos<f64> {
    #[expect(clippy::cast_precision_loss, reason = "a day in nanoseconds fits the 53 bits of an f64")]
    let limit = limit.get() as f64;
    Nanos::<f64>::bounded(limit)
}

/// The samples of a track since its start or the last gap a caller asked for.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    start: Nanos<i64>,
    count: Count<Sample, u64>,
    /// The last samples did not go on the track: the next say their time.
    is_broken: bool,
}

/// Samples of one call.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Block {
    /// When the first is taken, on the program's clock.
    pub(crate) at: Nanos<i64>,
    /// It goes on where the block before it ended.
    pub(crate) follows: bool,
    /// All channels of one sample after the other, each finite.
    pub(crate) values: Vec<f64>,
}

impl Run {
    /// The run that `count` samples go on, taken from `given` on, or up to `now` where no time is given. `None` stands for a
    /// track without samples.
    pub(crate) fn placed(
        run: Option<Self>,
        pace: &Pace,
        (name, count): (&str, Count<Sample, u64>),
        (given, now): (Option<Nanos<i64>>, Nanos<i64>),
    ) -> Result<Self, LogError> {
        let new = |start: Nanos<i64>| Self { start, count: Count::new(0), is_broken: true };
        let by_clock = Nanos::new(now.get().saturating_sub(pace.length(count).get()));
        let Some(run) = run else {
            return Ok(new(given.unwrap_or(by_clock)));
        };
        let next = run.next(pace);
        match given {
            Some(at) if at.get().saturating_sub(next.get()).saturating_abs() <= pace.slack().get() => Ok(run),
            Some(at) if at.get() < next.get() => Err(LogError::Order(name.to_owned())),
            Some(at) => Ok(new(at)),
            None if by_clock.get().saturating_sub(next.get()) > BEHIND_MAX.get() => Ok(new(by_clock)),
            None => Ok(run),
        }
    }

    /// When the sample after its last is taken.
    fn next(&self, pace: &Pace) -> Nanos<i64> {
        self.time_of(pace, Count::new(0))
    }

    /// When the sample `more` after its last is taken.
    fn time_of(&self, pace: &Pace, more: Count<Sample, u64>) -> Nanos<i64> {
        let count = Count::new(self.count.get().saturating_add(more.get()));
        Nanos::new(self.start.get().saturating_add(pace.length(count).get()))
    }

    /// Goes on with samples that do not reach the track, so the next leave a gap.
    pub(crate) fn skip(&mut self, count: Count<Sample, u64>) {
        self.count = Count::new(self.count.get().saturating_add(count.get()));
        self.is_broken = true;
    }

    /// Goes on with `values`, cut into calls. A sample with a number that is not finite is left out and leaves a gap.
    pub(crate) fn cut(&mut self, pace: &Pace, values: &[f64]) -> Vec<Block> {
        let channels = usize::from(pace.channels.get());
        let numbers_max = MADE_NUMBERS_MAX / channels * channels;
        let mut blocks: Vec<Block> = Vec::new();
        for (sample, nth) in values.chunks_exact(channels).zip(0..) {
            if sample.iter().any(|number| !number.is_finite()) {
                self.is_broken = true;
                continue;
            }
            match blocks.last_mut().filter(|block| !self.is_broken && block.values.len() < numbers_max) {
                Some(block) => block.values.extend_from_slice(sample),
                None => blocks.push(Block {
                    at: self.time_of(pace, Count::new(nth)),
                    follows: !self.is_broken,
                    values: sample.to_vec(),
                }),
            }
            self.is_broken = false;
        }
        self.count = Count::new(self.count.get().saturating_add(samples(values, pace.channels).get()));
        blocks
    }
}

/// How many samples of `channels` the numbers `values` are.
pub(crate) fn samples(values: &[f64], channels: NonZeroU16) -> Count<Sample, u64> {
    let count = values.len() / usize::from(channels.get());
    Count::new(u64::try_from(count).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::{Pace, Run};
    use crate::{LogError, Samples, Unit};
    use core::num::NonZeroU16;
    use sw_capture_api::MADE_NUMBERS_MAX;
    use ww_si::{Count, Hertz, Nanos};

    /// A pace of 1 kHz with `channels`.
    fn pace(channels: u16) -> Pace {
        let samples = Samples {
            values: Vec::new(),
            unit: Unit::plain(),
            rate: Hertz::base(1_000.0),
            channels: NonZeroU16::new(channels).expect("some"),
        };
        Pace::of("wave", &samples).expect("a pace")
    }

    fn placed(run: Option<Run>, count: u64, given: Option<i64>, now: i64) -> Result<Run, LogError> {
        Run::placed(run, &pace(1), ("wave", Count::new(count)), (given.map(Nanos::new), Nanos::new(now)))
    }

    #[test]
    fn a_long_block_is_cut_into_calls_that_follow_each_other() {
        let mut run = placed(None, 40_000, Some(0), 0).expect("placed");
        let blocks = run.cut(&pace(1), &vec![1.0; 40_000]);
        let told: Vec<_> = blocks.iter().map(|block| (block.at.get(), block.follows, block.values.len())).collect();
        let second = i64::try_from(MADE_NUMBERS_MAX).expect("small") * 1_000_000;
        assert_eq!(told, [(0, false, 16_384), (second, true, 16_384), (2 * second, true, 7_232)]);
    }

    #[test]
    fn whole_samples_go_in_a_call_whatever_the_channels() {
        let mut run = placed(None, 10_000, Some(0), 0).expect("placed");
        let blocks = run.cut(&pace(3), &vec![1.0; 30_000]);
        assert!(blocks.iter().all(|block| block.values.len() % 3 == 0 && block.values.len() <= MADE_NUMBERS_MAX));
    }

    #[test]
    fn a_number_that_is_none_leaves_a_gap() {
        let mut run = placed(None, 4, Some(0), 0).expect("placed");
        let blocks = run.cut(&pace(1), &[1.0, f64::NAN, 3.0, 4.0]);
        let told: Vec<_> = blocks.iter().map(|block| (block.at.get(), block.follows, block.values.clone())).collect();
        assert_eq!(told, [(0, false, vec![1.0]), (2_000_000, false, vec![3.0, 4.0])]);
    }

    #[test]
    fn a_block_without_a_time_ends_now_and_the_next_goes_on() {
        let mut run = placed(None, 100, None, 500_000_000).expect("placed");
        let first = run.cut(&pace(1), &[1.0; 100]);
        assert_eq!(first[0].at.get(), 400_000_000);
        // it comes 3 ms late, and still follows
        let mut run = placed(Some(run), 100, None, 603_000_000).expect("placed");
        let second = run.cut(&pace(1), &[1.0; 100]);
        assert_eq!((second[0].at.get(), second[0].follows), (500_000_000, true));
        // the program stood still for a while
        let mut run = placed(Some(run), 100, None, 5_000_000_000).expect("placed");
        let third = run.cut(&pace(1), &[1.0; 100]);
        assert_eq!((third[0].at.get(), third[0].follows), (4_900_000_000, false));
    }

    #[test]
    fn a_time_before_the_last_sample_is_refused() {
        let mut run = placed(None, 10, Some(0), 0).expect("placed");
        run.cut(&pace(1), &[1.0; 10]);
        assert!(placed(Some(run.clone()), 1, Some(10_400_000), 0).is_ok(), "where they go on, as good as told");
        assert_eq!(placed(Some(run), 1, Some(5_000_000), 0).err(), Some(LogError::Order("wave".to_owned())));
    }
}
