//! The lane of an analyzer's channels: a bank of digital signals, one wire for each channel, which holds where they change.

use crate::rate::period;
use crate::{Lane, lane_label};
use core::num::NonZeroU16;
use sw_capture::{DEVICE_DIMENSION, Ticks};
use sw_track_defs::{BankSignalShape, BankTrack};
use ww_si::exact_units::Range;
use ww_si::units::{Channel, Item as Level};
use ww_si::{Count, Index};
use ww_tape::TrackDefOwned;
use ww_tape::bank::SignalLevels;

/// Most levels whose changes are written in one go: a chunk of the store takes twice as many changes.
const PIECE_MAX: Count<Level, u32> = Count::new(1 << 21);

/// The channels of a lane, at least one.
pub(crate) type Channels = Count<Channel, u32, Range<1, { u32::MAX as i64 }>>;

/// `levels`, whole samples of `channels` channels, in the pieces they are written in.
pub(crate) fn pieces(levels: &[bool], channels: Channels) -> impl Iterator<Item = &[bool]> {
    let channels = channels.get();
    levels.chunks((PIECE_MAX.get() / channels).max(1).saturating_mul(channels) as usize)
}

/// How many channels `lane` has; `None` for one without a channel.
pub(crate) fn channels_of(lane: &Lane<'_>) -> Option<Channels> {
    Channels::try_new(u32::try_from(lane.channels.len()).ok()?).ok()
}

/// The lane of `lane`, as track `number` on `clock`; `None` for one without a channel, or a rate no time is counted with.
///
/// Its signals have no name here: the mark of a capture names the channels, and a person the rows.
pub(crate) fn lane_def(lane: &Lane<'_>, at: (u32, u32)) -> Option<TrackDefOwned> {
    let (num, den) = period(lane.rate)?.parts();
    // a level is seen at the next sample
    let early = Ticks(i64::try_from(num.div_ceil(den.max(1))).ok()?);
    let wire = BankSignalShape {
        scope: &[],
        name: "",
        width: NonZeroU16::MIN,
        levels: SignalLevels::Two,
    };
    let shape = BankTrack {
        label: &lane_label(lane.analyzer, lane.channels),
        dimensions: &[(DEVICE_DIMENSION, lane.role)],
        signals: &vec![wire; lane.channels.len()],
        early,
    };
    (!lane.channels.is_empty()).then(|| shape.def(at))
}

/// What the channels did from sample to sample: where each of them is at another level than before.
#[derive(Debug)]
pub(crate) struct Turns {
    /// The last level of each channel; `None` where nothing is known before the next sample.
    last: Vec<Option<bool>>,
    /// The ticks of the channel asked for last, and the level from each of them on.
    turned_at: Vec<i64>,
    words: Vec<u64>,
}

impl Turns {
    pub(crate) fn new(channels: Channels) -> Self {
        Self {
            last: vec![None; channels.get() as usize],
            turned_at: Vec::new(),
            words: Vec::new(),
        }
    }

    /// Samples are missing: the next one says what each channel is.
    pub(crate) fn lose(&mut self) {
        self.last.fill(None);
    }

    /// The ticks at which `channel` turns over in `levels`, whole samples of all channels, and its level from each of them
    /// on. `tick` gives the tick of a sample by its place in `levels`. Asked once for each channel and piece.
    pub(crate) fn of(&mut self, channel: Index<Channel, u32>, levels: &[bool], tick: impl Fn(u64) -> i64) -> (&[i64], &[u64]) {
        let (channels, place) = (self.last.len().max(1), channel.get() as usize);
        self.turned_at.clear();
        self.words.clear();
        if let Some(last) = self.last.get_mut(place) {
            for (sample, level) in (0_u64..).zip(levels.iter().skip(place).step_by(channels)) {
                if last.replace(*level) != Some(*level) {
                    self.turned_at.push(tick(sample));
                    self.words.push(u64::from(*level));
                }
            }
        }
        (&self.turned_at, &self.words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rate::exact;
    use sw_api_types::SessionTime;
    use ww_si::{Hertz, Nanos};

    #[test]
    fn a_channel_turns_where_its_level_is_another_and_after_a_loss() {
        let mut turns = Turns::new(Channels::try_new(2).expect("2 is a number of channels"));
        let mut of = |channel: u32, levels: &[bool], is_lost: bool| {
            if is_lost {
                turns.lose();
            }
            let (ticks, words) = turns.of(Index::new(channel), levels, |sample| 10 * i64::try_from(sample).expect("few"));
            (ticks.to_vec(), words.to_vec())
        };
        let levels = [true, false, true, true, false, true];
        assert_eq!(of(0, &levels, false), (vec![0, 20], vec![1, 0]), "its first level, then the edge");
        assert_eq!(of(1, &levels, false), (vec![0, 10], vec![0, 1]));
        assert_eq!(of(0, &[false, true], false), (vec![], vec![]), "as it was in the piece before");
        assert_eq!(of(0, &[false, true], true), (vec![0], vec![0]), "said again after a loss");
    }

    #[test]
    fn a_lane_has_a_wire_for_each_channel_and_tells_the_time_of_a_sample() {
        let channels = [Index::new(0), Index::new(1)];
        let lane = |channels| Lane {
            role: "la0",
            analyzer: "logic",
            channels,
            rate: exact(Hertz::mega(48_u32)).expect("a rate"),
            start: SessionTime::new(Nanos::new(0)),
        };
        let def = lane_def(&lane(&channels), (1, 1)).expect("a lane");
        assert_eq!(sw_track_defs::rows_of(&def), Some(Count::new(2)));
        let ww_tape::TrackKindOwned::Levels(bank) = &def.kind else {
            panic!("a bank");
        };
        assert_eq!(bank.early, 21, "a sample lasts 20.8 ns");
        assert!(lane_def(&lane(&[]), (1, 1)).is_none());
    }
}
