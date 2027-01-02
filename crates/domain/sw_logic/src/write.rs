//! A capture written as a run of its own: one lane of all its channels, and the marks of where it was taken and triggered.

use crate::bank::{Channels, Turns, channels_of, lane_def, pieces};
use crate::rate::{period, tick};
use core::fmt;
use core::future::poll_fn;
use eventfull_feed::{BankLevels, EventRef, FormError, LevelsBatch, LevelsRun, TrackForm, TrackShape, WriteItems as _};
use eventfull_feed_api::HowOwned;
use eventfull_feed_store::{OutputError, StoreOutput, StoreRecordings};
use eventfull_reader_api::{BeginError, FoundClockOwned, FoundTrackOwned, RecordingOwned, RecordingSink as _};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::SessionTime;
use sw_capture::eventfull_store::Store;
use sw_capture::eventfull_store::describe::clock_to_tape;
use sw_capture::{DEVICE_DIMENSION, EventsTrack, Tick, TickSpan};
use sw_items::ITEMS;
use sw_items::logic::{ANALYZER_DIMENSION, LOGIC_MARK_LABEL, LOGIC_MARK_PATH, LogicMarkOwned, LogicTakeOwned, LogicWhatOwned};
use sw_session::{Arrived, ImportRun};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::exact_units::Ratio64;
use ww_si::units::{Channel, Sample};
use ww_si::{Bytes, Count, Index, Nanos};
use ww_tape::levels::BankShape;
use ww_tape::{ClockDefOwned, ClockNum, DescribeOwned, ItemNum, TrackDefOwned, TrackNum, TrackRepeat};

/// The number of the run's clock.
const CLOCK: u32 = 1;
/// The number of the lane.
const LANE: TrackNum = TrackNum::new(1);
/// The number of the track of marks.
const MARKS: TrackNum = TrackNum::new(2);

/// Where a capture goes.
#[derive(Debug, Clone, Copy)]
pub struct Lane<'a> {
    /// The role of the device.
    pub role: &'a str,
    /// The analyzer's path in the device's API: `logic`.
    pub analyzer: &'a str,
    /// Its channels on the device, in the order of the lane's.
    pub channels: &'a [Index<Channel, u8>],
    /// The samples a second the device set, as [exact](crate::rate::exact) gave it.
    pub rate: Ratio64,
    /// When the first sample was taken.
    pub start: SessionTime,
}

/// Why a capture is not written.
#[derive(Debug)]
pub enum TakeError {
    /// The lane has no channel, or a rate no time is counted with.
    Shape,
    /// The store takes no run.
    Begin(BeginError),
    /// The store, or the disk, takes no more.
    Write(OutputError),
    /// The run does not end.
    End(eventfull_feed::RunsError),
    /// The lane is no bank a store takes.
    Form(FormError),
    /// A mark or the lane does not encode.
    Encode(ww_api::shrink_wrap::Error),
    /// The clock of the run is none that is stored.
    Clock(String),
}

impl fmt::Display for TakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape => f.write_str("the capture has no channel, or no rate"),
            Self::Begin(error) => write!(f, "the store takes no capture: {error:?}"),
            Self::Write(error) => write!(f, "the capture is not stored: {error}"),
            Self::End(error) => write!(f, "the capture does not end: {error}"),
            Self::Form(error) => write!(f, "the lane of the capture is not stored: {error}"),
            Self::Encode(error) => write!(f, "a part of the capture does not encode: {error}"),
            Self::Clock(error) => write!(f, "the capture's clock is not stored: {error}"),
        }
    }
}

impl core::error::Error for TakeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Write(error) => Some(error),
            Self::End(error) => Some(error),
            Self::Form(error) => Some(error),
            Self::Encode(error) => Some(error),
            Self::Shape | Self::Begin(_) | Self::Clock(_) => None,
        }
    }
}

/// The label of the lane of `channels` of `analyzer`, which is also its path as a source: `logic:0-3`, `logic:7,2`.
///
/// Captures of the same channels share a lane; those of others get one of their own, as a lane has the same rows all along.
#[must_use]
pub fn lane_label(analyzer: &str, channels: &[Index<Channel, u8>]) -> String {
    let mut stretches: Vec<(u8, u8)> = Vec::new();
    for channel in channels.iter().map(|channel| channel.get()) {
        match stretches.last_mut() {
            Some((_, last)) if last.checked_add(1) == Some(channel) => *last = channel,
            _ => stretches.push((channel, channel)),
        }
    }
    let told = |(first, last): &(u8, u8)| {
        if first == last {
            first.to_string()
        } else {
            format!("{first}-{last}")
        }
    };
    format!("{analyzer}:{}", stretches.iter().map(told).collect::<Vec<_>>().join(","))
}

/// Writes one capture. Nothing shows it until the session does; dropped, or its import dropped, nothing of it stays.
pub struct TakeWriter {
    runs: StoreRecordings,
    out: StoreOutput,
    channels: Channels,
    turns: Turns,
    /// What each channel is after the last sample written.
    levels: BankLevels,
    /// The number of the next change.
    next_item: ItemNum,
    written: u64,
    /// The time from one sample to the next, in nanoseconds.
    period: Ratio64,
    start: SessionTime,
}

impl TakeWriter {
    /// Begins the run `run` in `store`, under the `name` of its import, for `lane`. `may_write` is asked before each write
    /// whether the disk has room.
    ///
    /// # Errors
    ///
    /// [TakeError] when the lane has no channel or the store refuses.
    pub fn begin(
        (store, name): (Arc<Store>, &str),
        run: ImportRun,
        lane: &Lane<'_>,
        may_write: impl Fn(Bytes<u64>) -> bool + Send + Sync + 'static,
    ) -> Result<Self, TakeError> {
        let period = period(lane.rate).ok_or(TakeError::Shape)?;
        let channels = channels_of(lane).ok_or(TakeError::Shape)?;
        let defs = [lane_def(lane, (LANE.get(), CLOCK)).ok_or(TakeError::Shape)?, marks_def(lane)];
        let levels = BankLevels::unknown(shape_of(&defs[0])?);
        let clock = clock_to_tape(CLOCK, &run.clock);
        let recording = recording(name, &run, &defs)?;
        let next = Mutex::new(Some((run.record, run.options)));
        let begin = move |_: &RecordingOwned| {
            let given = next.lock().unwrap_or_else(PoisonError::into_inner).take();
            given.ok_or_else(|| BeginError::Refused { reason: "A capture is one run.".to_owned() })
        };
        let mut runs = StoreRecordings::new(store, name, begin).with_room(may_write);
        let (_, mut out) = runs.begin(&recording, &[LANE, MARKS]).map_err(TakeError::Begin)?;
        define(&mut out, clock, defs).map_err(TakeError::Write)?;
        Ok(Self {
            runs,
            out,
            channels,
            turns: Turns::new(channels),
            levels,
            next_item: ItemNum::ZERO,
            written: 0,
            period,
            start: lane.start,
        })
    }

    /// The samples written so far.
    #[must_use]
    pub fn written(&self) -> Count<Sample, u64> {
        Count::new(self.written)
    }

    /// Writes `levels`, whole samples of all channels, once there is room.
    ///
    /// # Errors
    ///
    /// [TakeError::Write] when the store or the disk takes no more.
    pub async fn push(&mut self, levels: &[bool]) -> Result<(), TakeError> {
        for piece in pieces(levels, self.channels) {
            poll_fn(|cx| self.out.poll_room(cx)).await.map_err(TakeError::Write)?;
            let samples = piece.len().checked_div(self.channels.get() as usize).unwrap_or(0);
            let next = self.written.saturating_add(samples as u64);
            let batch = self.batch(piece, next);
            self.out.push_levels(&batch).map_err(TakeError::Write)?;
            self.levels = batch.levels_at_end();
            let changes = u64::try_from(batch.len()).ok().and_then(|changes| self.next_item.checked_add(changes));
            self.next_item = changes.ok_or(TakeError::Shape)?;
            self.written = next;
        }
        Ok(())
    }

    /// What the channels do in `levels`, the samples from the last one written up to `next`.
    fn batch(&mut self, levels: &[bool], next: u64) -> LevelsBatch {
        let (first, period) = (self.written, self.period);
        let mut runs = Vec::new();
        for signal in 0..self.channels.get() {
            let (ticks, words) = self.turns.of(Index::new(signal), levels, |at| tick(period, first.saturating_add(at)));
            if ticks.is_empty() {
                continue;
            }
            let mut run = LevelsRun::new(signal, 1);
            ticks.iter().zip(words).for_each(|(tick, word)| run.changes.push_word(*tick, *word));
            runs.push(run);
        }
        LevelsBatch {
            track: LANE,
            first_item: self.next_item,
            from: Tick(self.at(first)),
            to: Tick(self.at(next)),
            start: self.levels.clone(),
            runs,
        }
    }

    /// Ends the capture with its marks: what it was set to, `take`, over its samples, and the sample that `triggered` it.
    ///
    /// # Errors
    ///
    /// [TakeError] when the marks do not encode or the run does not end.
    pub async fn end(mut self, take: LogicTakeOwned, triggered: Option<Index<Sample, u32>>) -> Result<Arrived, TakeError> {
        let end = self.at(self.written);
        self.mark((0, end), LogicWhatOwned::Taken(take)).await?;
        if let Some(sample) = triggered {
            let at = self.at(u64::from(sample.get()));
            self.mark((at, at), LogicWhatOwned::Triggered).await?;
        }
        for track in [LANE, MARKS] {
            self.out.end(track, &HowOwned::Finished).map_err(TakeError::Write)?;
        }
        self.runs.end(self.out, &HowOwned::Finished).map_err(TakeError::End)?;
        let stored = self.runs.stored().last().ok_or(TakeError::Shape)?;
        Ok(Arrived {
            run: stored.run,
            tracks: stored.tracks.clone(),
            span: TickSpan::new(Tick(0), Tick(end)).ok_or(TakeError::Shape)?,
            // captures of an analyzer lie beside each other on its lane, each over its own time
            layer: true,
        })
    }

    /// The tick of sample `sample`.
    fn at(&self, sample: u64) -> i64 {
        tick(self.period, sample)
    }

    async fn mark(&mut self, (start, end): (i64, i64), what: LogicWhatOwned) -> Result<(), TakeError> {
        let time = |tick: i64| Nanos::new(self.start.raw().saturating_add(tick));
        let mark = LogicMarkOwned { start: time(start), end: time(end), what };
        let payload = mark.to_ww_bytes_owned().map_err(TakeError::Encode)?;
        poll_fn(|cx| self.out.poll_room(cx)).await.map_err(TakeError::Write)?;
        let item = EventRef {
            start: Tick(start),
            end: Tick(end),
            flags: 0,
            payload: &payload,
            relations: &[],
        };
        self.out.push(MARKS, item).map_err(TakeError::Write)
    }
}

/// The recording of a capture whose run is `run`, with the tracks `defs`.
fn recording(name: &str, run: &ImportRun, defs: &[TrackDefOwned; 2]) -> Result<RecordingOwned, TakeError> {
    let clock = (&run.clock).try_into().map_err(|error| TakeError::Clock(format!("{error:?}")))?;
    let found = |def: &TrackDefOwned| FoundTrackOwned { def: def.clone(), amount: None };
    Ok(RecordingOwned {
        name: name.to_owned(),
        conditions: Vec::new(),
        start: None,
        about: None,
        clocks: vec![FoundClockOwned { number: ClockNum::new(CLOCK), clock }],
        bundles: Vec::new(),
        tracks: defs.iter().map(found).collect(),
    })
}

fn define(out: &mut StoreOutput, clock: ClockDefOwned, defs: [TrackDefOwned; 2]) -> Result<(), OutputError> {
    out.define(&DescribeOwned::Clock(clock))?;
    defs.into_iter().try_for_each(|def| out.define(&DescribeOwned::Track(def)))
}

/// What the signals of the lane `def` are.
fn shape_of(def: &TrackDefOwned) -> Result<Arc<BankShape>, TakeError> {
    let record = DescribeOwned::Track(def.clone()).to_ww_bytes_owned().map_err(TakeError::Encode)?;
    match TrackForm::read(&record).map_err(TakeError::Form)?.shape {
        TrackShape::Levels(shape) => Ok(shape),
        TrackShape::Events { .. } | TrackShape::Series { .. } => Err(TakeError::Shape),
    }
}

/// The track of the marks.
fn marks_def(lane: &Lane<'_>) -> TrackDefOwned {
    let shape = EventsTrack {
        label: LOGIC_MARK_LABEL,
        dimensions: &[(ANALYZER_DIMENSION, lane.analyzer), (DEVICE_DIMENSION, lane.role)],
        item_crate: ITEMS.version,
        item_path: LOGIC_MARK_PATH,
        item_wire: ITEMS.wire,
        spans: true,
    };
    shape.def((MARKS.get(), CLOCK), TrackRepeat::Stream, ITEMS.hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lane_is_named_by_its_channels_in_their_order() {
        let of = |channels: &[u8]| lane_label("logic", &channels.iter().map(|at| Index::new(*at)).collect::<Vec<_>>());
        assert_eq!(of(&[0, 1, 2, 3]), "logic:0-3");
        assert_eq!(of(&[7, 2]), "logic:7,2");
        assert_eq!(of(&[0, 2, 3, 9, 8]), "logic:0,2-3,9,8");
    }
}
