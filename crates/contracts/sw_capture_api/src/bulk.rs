//! Many samples at once, as a stream of blocks (SCR-1): a reply of `items` ends at [READ_REPLY_MAX](crate::READ_REPLY_MAX).

use crate::{ItemPlace, NAME_MAX};
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::exact_units::Ratio64;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most samples in one block: with a time for each it takes 32 KiB.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const BLOCK_SAMPLES_MAX: usize = 2048;

/// Which samples to read.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SamplesSpec {
    /// The track: a series or a state of numbers.
    pub track: TrackRef,
    /// Which of its channels, 0 the first.
    pub channel: u16,
    /// The time to read.
    pub range: TimeRange,
    /// Only the samples after this one: the `last` of the last block taken, to go on where a reader stopped.
    #[default = None]
    pub after: Option<ItemPlace>,
}

/// The times of a block's samples.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum BlockTimes<'i> {
    /// The samples lie evenly: the first at `start`, each `step` after the one before.
    Even {
        /// When the first lies.
        start: SessionTime,
        /// The time between two, to the nearest nanosecond where `rate` is given.
        step: Nanos<u64>,
        /// Samples per second, exact: 48000/1. Sample `n` lies at `start` + `n` / `rate`, to the nanosecond. `None`
        /// for items that only happen to lie evenly: their `step` is exact.
        #[default = None]
        rate: Option<Ratio64>,
    },
    /// Each sample has a time of its own, as many as there are values.
    Each(MaxLen<RefVec<'i, SessionTime>, BLOCK_SAMPLES_MAX>),
}

/// Samples that follow each other in time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct SampleBlock<'i> {
    /// When its samples lie.
    pub times: BlockTimes<'i>,
    /// Their values, in [Self::unit].
    pub values: MaxLen<RefVec<'i, f64>, BLOCK_SAMPLES_MAX>,
    /// The values' unit: `V`; empty for a plain number.
    pub unit: MaxLen<&'i str, NAME_MAX>,
    /// Samples lost between the block before and this one.
    pub lost: Count<Item, u64>,
    /// Its last sample: as `after` it goes on with the next one. `None` only from a version before this field.
    #[default = None]
    pub last: Option<ItemPlace>,
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use sw_api_types::{RunId, TrackId};
    use ww_si::Index;

    /// The types as they were before `after`, `rate` and `last`.
    mod before {
        use super::super::{BLOCK_SAMPLES_MAX, Count, Item, NAME_MAX, Nanos, SessionTime, TimeRange, TrackRef};
        use ww_api::prelude::*;

        #[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
        pub struct SamplesSpec {
            pub track: TrackRef,
            pub channel: u16,
            pub range: TimeRange,
        }

        #[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
        pub enum BlockTimes<'i> {
            Even { start: SessionTime, step: Nanos<u64> },
            Each(MaxLen<RefVec<'i, SessionTime>, BLOCK_SAMPLES_MAX>),
        }

        #[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
        pub struct SampleBlock<'i> {
            pub times: BlockTimes<'i>,
            pub values: MaxLen<RefVec<'i, f64>, BLOCK_SAMPLES_MAX>,
            pub unit: MaxLen<&'i str, NAME_MAX>,
            pub lost: Count<Item, u64>,
        }
    }

    const START: SessionTime = SessionTime::new(Nanos::new(7));

    fn track() -> TrackRef {
        TrackRef { run: RunId { record: [1; 16], nonce: 2 }, track: TrackId(3) }
    }

    fn written(value: &impl SerializeShrinkWrapOwned) -> Vec<u8> {
        value.to_ww_bytes_owned().expect("it encodes")
    }

    #[test]
    fn a_reader_of_before_goes_on_with_a_block_of_now() {
        let place = ItemPlace { track: track(), at: START, nth: Index::new(0) };
        let now = SampleBlockOwned {
            times: BlockTimesOwned::Even {
                start: START,
                step: Nanos::new(20_833),
                rate: Ratio64::int(48_000),
            },
            values: MaxLen::new(vec![0.5, 0.25]).expect("two"),
            unit: MaxLen::new("V".to_owned()).expect("short"),
            lost: Count::new(4),
            last: Some(place),
        };
        let read = before::SampleBlockOwned::from_ww_bytes_owned(&written(&now)).expect("it still reads");
        assert_eq!(read.times, before::BlockTimesOwned::Even { start: START, step: Nanos::new(20_833) });
        assert_eq!((read.values.as_slice(), read.unit.as_str(), read.lost.get()), (&[0.5, 0.25][..], "V", 4));
        let back = SampleBlockOwned::from_ww_bytes_owned(&written(&read)).expect("and the other way");
        let times = BlockTimesOwned::Even { start: START, step: Nanos::new(20_833), rate: None };
        assert_eq!(back, SampleBlockOwned { times, last: None, ..now });
    }

    #[test]
    fn a_question_of_before_asks_for_the_whole_range() {
        let range = TimeRange::new(START, SessionTime::new(Nanos::new(9))).expect("a range");
        let asked = before::SamplesSpec { track: track(), channel: 1, range };
        let read = SamplesSpec::from_ww_bytes_owned(&written(&asked)).expect("it still reads");
        assert_eq!(read, SamplesSpec { track: track(), channel: 1, range, after: None });
    }
}
