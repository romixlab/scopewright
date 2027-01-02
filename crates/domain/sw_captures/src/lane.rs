//! Where digital channels go: a bank with a signal for each of them, which shows as one lane, and a mark that names them, as
//! a capture of a device puts them.
//!
//! This is the only module that defines and writes digital channels: [Lane] says what they are, `Changes` writes them.

use crate::recording::CLOCK;
use core::num::NonZeroU16;
use eventfull_reader_module::api::FoundTrackOwned;
use eventfull_reader_module::signal::{GapCause, Levels};
use eventfull_reader_module::tables::{ConditionOwned, ConditionValueOwned};
use eventfull_reader_module::{EventItems, Recording, Result as ReadResult, failed};
use std::collections::BTreeSet;
use sw_capture::{EventsTrack, Tick, Ticks};
use sw_items::ITEMS;
use sw_items::logic::{
    ANALYZER_DIMENSION, LOGIC_LENGTH_CONDITION, LOGIC_LINES_MAX, LOGIC_MARK_LABEL, LOGIC_MARK_PATH, LOGIC_NAME_MAX, LOGIC_RATE_CONDITION,
    LogicLineOwned, LogicMarkOwned, LogicTakeOwned, LogicWayOwned, LogicWhatOwned,
};
use sw_items::tape::FILE_DIMENSION;
use sw_logic::lane_label;
use sw_track_defs::{BANK_ROWS_MAX, BankSignalShape, BankTrack};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::exact_units::Ratio64;
use ww_si::units::{Channel, Item as Change, Sample};
use ww_si::{Count, Hertz, Index, Nanos};
use ww_tape::bank::SignalLevels;
use ww_tape::{TrackNum, TrackRepeat};

/// Most channels of a lane: a channel is numbered by a byte. So all channels of a file are in one bank.
pub const CHANNELS_MAX: Count<Channel, u32> = Count::new(256);
const _: () = assert!(BANK_ROWS_MAX.get() >= 256, "a bank of so many shows as one lane");
/// Changes after which a bank is told how far the file is read: what it is not told waits in memory.
const WAITING_MAX: Count<Change, u32> = Count::new(64 << 10);
/// The analyzer of a lane, as that of a device is called, so that the lane has its names and its menus.
const ANALYZER: &str = "logic";
/// The number of the lane.
const LANE: TrackNum = TrackNum::new(1);
/// The number of the track of marks.
const MARKS: TrackNum = TrackNum::new(2);

/// One digital channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Its number on the analyzer, from 0.
    pub number: Index<Channel, u8>,
    /// Its name.
    pub name: String,
}

/// The digital channels of a file, which are sampled together.
#[derive(Debug, Clone, PartialEq)]
pub struct Lane {
    /// The channels, in the order of the values of a sample.
    pub lines: Vec<Line>,
    /// The samples a second.
    pub rate: Ratio64,
    /// How long before the time the file gives a channel may have changed: a sample. 0 where the file does not say its rate.
    pub early: Ticks,
    /// The samples of the file.
    pub samples: Count<Sample, u64>,
}

impl Lane {
    /// The label of its track.
    pub(crate) fn label(&self) -> String {
        let numbers: Vec<_> = self.lines.iter().map(|line| line.number).collect();
        lane_label(ANALYZER, &numbers)
    }

    /// The names of the signals: whole, also where a mark has no room for them, and each another one, as an export tells its
    /// lines apart by them. A further channel of a name gets a number behind it.
    fn names(&self) -> Vec<String> {
        let mut taken: BTreeSet<String> = self.lines.iter().map(|line| line.name.clone()).collect();
        let mut names: Vec<String> = Vec::with_capacity(self.lines.len());
        for line in &self.lines {
            let mut own = line.name.clone();
            let mut again = 2;
            while !own.is_empty() && names.contains(&own) {
                let next = format!("{} ({again})", line.name);
                again += 1;
                if taken.insert(next.clone()) {
                    own = next;
                }
            }
            names.push(own);
        }
        names
    }

    /// Whether a mark holds the names of all its channels.
    fn is_named(&self) -> bool {
        self.lines.len() <= LOGIC_LINES_MAX
    }

    /// Its tracks, in the file `file_name`.
    ///
    /// # Errors
    ///
    /// It has no channel, or too many.
    pub(crate) fn tracks(&self, file_name: &str) -> ReadResult<Vec<FoundTrackOwned>> {
        if self.lines.is_empty() || self.lines.len() > CHANNELS_MAX.get() as usize {
            return Err(failed("The digital channels are none or too many."));
        }
        let names = self.names();
        let signal = |name| BankSignalShape {
            scope: &[],
            name,
            width: NonZeroU16::MIN,
            levels: SignalLevels::Two,
        };
        let signals: Vec<BankSignalShape<'_>> = names.iter().map(|name| signal(name.as_str())).collect();
        let bank = BankTrack {
            label: &self.label(),
            dimensions: &[(FILE_DIMENSION, file_name)],
            signals: &signals,
            early: self.early,
        };
        let def = bank.def((LANE.get(), CLOCK.get()));
        // how many changes there are, only the reading tells
        let mut tracks = vec![FoundTrackOwned { def, amount: None }];
        if self.is_named() {
            let marks = EventsTrack {
                label: LOGIC_MARK_LABEL,
                dimensions: &[(ANALYZER_DIMENSION, ANALYZER), (FILE_DIMENSION, file_name)],
                item_crate: ITEMS.version,
                item_path: LOGIC_MARK_PATH,
                item_wire: ITEMS.wire,
                spans: true,
            };
            let def = marks.def((MARKS.get(), CLOCK.get()), TrackRepeat::Stream, ITEMS.hash);
            tracks.push(FoundTrackOwned { def, amount: None });
        }
        Ok(tracks)
    }

    /// Its rate and its length: a bank holds changes alone, so its definition says neither.
    pub(crate) fn conditions(&self) -> Vec<ConditionOwned> {
        #[expect(clippy::cast_precision_loss, reason = "numbers to be read")]
        let float = |ratio: Ratio64| ratio.parts().0 as f64 / ratio.parts().1 as f64;
        #[expect(clippy::cast_precision_loss, reason = "a number to be read")]
        let samples = self.samples.get() as f64;
        let rate = float(self.rate);
        let said = [(LOGIC_RATE_CONDITION, rate, "Hz"), (LOGIC_LENGTH_CONDITION, samples / rate, "s")];
        let said = said.into_iter().filter(|(_, value, _)| value.is_finite());
        let said = said.map(|(name, value, unit)| ConditionOwned {
            name: name.to_owned(),
            value: ConditionValueOwned::Number { value, unit: unit.to_owned() },
        });
        said.collect()
    }

    /// Whether its changes are wanted.
    pub(crate) fn is_wanted(out: &Recording<'_>) -> bool {
        out.wants(LANE)
    }

    /// Writes the mark that names the channels, over `start..end`.
    pub(crate) async fn mark(&self, out: &mut Recording<'_>, (start, end): (Tick, Tick)) -> ReadResult<()> {
        if !self.is_named() {
            return Ok(());
        }
        let unfit = |error: &dyn core::fmt::Debug| failed(format!("The names of the channels cannot be written: {error:?}."));
        let lines = self.lines.iter().map(|line| {
            let name = MaxLen::new(cut(&line.name).to_owned()).map_err(|error| unfit(&error))?;
            Ok(LogicLineOwned { channel: line.number, name })
        });
        let lines = lines.collect::<ReadResult<Vec<_>>>()?;
        let rate = hertz(self.rate);
        let take = LogicTakeOwned {
            way: LogicWayOwned::Stream,
            lines: MaxLen::new(lines).map_err(|error| unfit(&error))?,
            rate_asked: rate,
            rate,
            threshold: None,
            samples: self.samples,
            ended: None,
        };
        let mark = LogicMarkOwned {
            start: Nanos::new(start.0),
            end: Nanos::new(end.0),
            what: LogicWhatOwned::Taken(take),
        };
        let payload = mark.to_ww_bytes_owned().map_err(|error| unfit(&error))?;
        let items = EventItems {
            starts: vec![start.0],
            ends: vec![end.0],
            flags: vec![0],
            lengths: vec![u32::try_from(payload.len()).map_err(failed)?],
            payload,
            ..EventItems::default()
        };
        out.item_columns(MARKS, items).await
    }

    /// What of the names a lane cannot show, in sentences.
    pub(crate) fn told(&self) -> Vec<String> {
        let name = |line: &Line| format!("{} {}", line.number.get(), line.name);
        if !self.is_named() {
            return vec![];
        }
        let long = self.lines.iter().filter(|line| cut(&line.name).len() < line.name.len()).map(name);
        let long: Vec<String> = long.collect();
        let told = (!long.is_empty()).then(|| format!("Names cut to {LOGIC_NAME_MAX} bytes: {}.", long.join(", ")));
        told.into_iter().collect()
    }
}

/// The level of a channel, or why it is not known.
pub(crate) type Level = Result<bool, GapCause>;

/// Writes where the channels of a lane change. A channel is not known before the file says its level.
///
/// What the channels do within one nanosecond is one change, to the last level they have in it.
#[derive(Debug)]
pub(crate) struct Changes {
    /// The time the file is at.
    at: Tick,
    /// The levels from there on.
    now: Vec<Level>,
    /// The levels written last.
    written: Vec<Level>,
    /// The changes since the bank was told how far the file is read.
    waiting: u32,
}

impl Changes {
    /// Those of `channels` channels.
    pub(crate) fn new(channels: Count<Channel, u32>) -> Self {
        let unknown = vec![Err(GapCause::NotStarted); channels.get() as usize];
        Self { at: Tick(0), now: unknown.clone(), written: unknown, waiting: 0 }
    }

    /// The levels from the time the file is at on, to be changed.
    pub(crate) fn levels(&mut self) -> &mut [Level] {
        &mut self.now
    }

    /// The file goes on at `at`, and until there the channels hold the levels they have. An earlier time than before says
    /// nothing.
    pub(crate) async fn go(&mut self, out: &mut Recording<'_>, at: Tick) -> ReadResult<()> {
        if at <= self.at {
            return Ok(());
        }
        self.write(out).await?;
        self.at = at;
        if self.waiting >= WAITING_MAX.get() {
            self.told(out).await?;
        }
        Ok(())
    }

    /// The file ends at `at`.
    pub(crate) async fn end(mut self, out: &mut Recording<'_>, at: Tick) -> ReadResult<()> {
        self.go(out, at).await?;
        self.told(out).await
    }

    /// Writes the levels that are others than those written last.
    async fn write(&mut self, out: &mut Recording<'_>) -> ReadResult<()> {
        for (signal, (now, written)) in (0_u32..).zip(self.now.iter().zip(&mut self.written)) {
            if now == written {
                continue;
            }
            match *now {
                Ok(level) => out.change(LANE, signal, self.at, Levels::of_bits(&[u64::from(level)])).await?,
                Err(why) => out.lose(LANE, signal, self.at, why).await?,
            }
            *written = *now;
            self.waiting = self.waiting.saturating_add(1);
        }
        Ok(())
    }

    /// Tells the bank how far the file is read.
    async fn told(&mut self, out: &mut Recording<'_>) -> ReadResult<()> {
        self.waiting = 0;
        out.advance(LANE, self.at).await
    }
}

/// How long a sample may last, in whole ticks, where one comes each `period` nanoseconds.
pub(crate) fn early(period: Ratio64) -> Ticks {
    let (num, den) = period.parts();
    Ticks(i64::try_from(num.div_ceil(den.max(1))).unwrap_or(i64::MAX))
}

/// As much of `name` as a mark holds.
fn cut(name: &str) -> &str {
    let end = (0..=LOGIC_NAME_MAX).rev().find(|end| name.is_char_boundary(*end));
    name.get(..end.unwrap_or(0)).unwrap_or(name)
}

/// `rate` as a quantity: exact where it is a whole number of hertz or megahertz.
fn hertz(rate: Ratio64) -> Hertz {
    const MEGA: u64 = 1_000_000;
    let (num, den) = rate.parts();
    if den == 1 {
        if let Ok(whole) = u32::try_from(num) {
            return Hertz::base(whole);
        }
        if let (0, Ok(mega)) = (num % MEGA, u32::try_from(num / MEGA)) {
            return Hertz::mega(mega);
        }
    }
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "a rate to be read, to seven digits"
    )]
    let near = (num as f64 / den as f64) as f32;
    Hertz::base(near)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_cut_between_letters() {
        assert_eq!(cut("SDA"), "SDA");
        assert_eq!(cut(&"x".repeat(40)), "x".repeat(32));
        let wide = format!("x{}", "\u{e9}".repeat(20));
        assert_eq!(cut(&wide).len(), 31, "the letter at the limit has two bytes");
    }

    #[test]
    fn channels_of_one_name_are_told_apart() {
        let line = |(number, name): (u8, &str)| Line { number: Index::new(number), name: name.to_owned() };
        let lane = Lane {
            lines: (0..).zip(["CS", "D", "D", "D (2)", "D", ""]).map(line).collect(),
            rate: Ratio64::ONE,
            early: Ticks(0),
            samples: Count::new(1),
        };
        assert_eq!(lane.names(), ["CS", "D", "D (3)", "D (2)", "D (4)", ""]);
    }

    #[test]
    fn a_sample_lasts_until_the_next_tick() {
        let of = |num, den| early(Ratio64::new(num, den).expect("a ratio")).0;
        assert_eq!([of(1_000, 1), of(125, 3), of(1, 2)], [1_000, 42, 1]);
    }

    #[test]
    fn a_rate_is_told_exactly_where_it_can_be() {
        let of = |num, den| hertz(Ratio64::new(num, den).expect("a ratio"));
        assert_eq!(of(24_000_000, 1), Hertz::base(24_000_000_u32));
        assert_eq!(of(6_250_000_000, 1), Hertz::mega(6_250_u32));
        assert_eq!(of(25, 2), Hertz::base(12.5_f32));
    }
}
