//! A capture written as a run of its own: one lane of all its channels, and the marks of where it was taken and triggered.

use crate::rate::period;
use core::fmt;
use core::future::poll_fn;
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_feed::{EventRef, WriteItems as _};
use eventfull_feed_api::HowOwned;
use eventfull_feed_store::{OutputError, StoreOutput, StoreRecordings};
use eventfull_reader_api::{BeginError, FoundClockOwned, FoundTrackOwned, RecordingOwned, RecordingSink as _};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::SessionTime;
use sw_capture::eventfull_store::Store;
use sw_capture::eventfull_store::describe::clock_to_tape;
use sw_capture::{DEVICE_DIMENSION, EventsTrack, SeriesTrack, Tick, TickSpan};
use sw_items::ITEMS;
use sw_items::logic::{ANALYZER_DIMENSION, LOGIC_MARK_LABEL, LOGIC_MARK_PATH, LogicMarkOwned, LogicTakeOwned, LogicWhatOwned};
use sw_session::{Arrived, ImportRun};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::exact_units::Ratio64;
use ww_si::units::{Channel, Sample};
use ww_si::{Bytes, Index, Magnitude, Nanos};
use ww_tape::{ClockDefOwned, ClockNum, DescribeOwned, Element, SeriesGrid, TrackDefOwned, TrackKindOwned, TrackNum, TrackRepeat};

/// The number of the run's clock.
const CLOCK: u32 = 1;
/// The number of the lane.
const LANE: TrackNum = TrackNum::new(1);
/// The number of the track of marks.
const MARKS: TrackNum = TrackNum::new(2);
/// The nanoseconds of a second.
const NANOS_A_SECOND: Ratio64 = Ratio64::int(1_000_000_000).expect("above zero");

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
    /// A mark does not encode.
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
            Self::Encode(error) => write!(f, "a mark of the capture does not encode: {error}"),
            Self::Clock(error) => write!(f, "the capture's clock is not stored: {error}"),
        }
    }
}

impl core::error::Error for TakeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Write(error) => Some(error),
            Self::End(error) => Some(error),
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
    channels: usize,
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
        let defs = [lane_def(lane, period)?, marks_def(lane)];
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
        let grid = SeriesGrid::start(0, 0, Magnitude::ONE);
        out.start_samples(LANE, grid).map_err(TakeError::Write)?;
        Ok(Self {
            runs,
            out,
            channels: lane.channels.len(),
            written: 0,
            period,
            start: lane.start,
        })
    }

    /// The samples written so far.
    #[must_use]
    pub fn written(&self) -> ww_si::Count<Sample, u64> {
        ww_si::Count::new(self.written)
    }

    /// Writes `levels`, whole samples of all channels, once there is room.
    ///
    /// # Errors
    ///
    /// [TakeError::Write] when the store or the disk takes no more.
    pub async fn push(&mut self, levels: &[bool]) -> Result<(), TakeError> {
        poll_fn(|cx| self.out.poll_room(cx)).await.map_err(TakeError::Write)?;
        self.out.push_samples(LANE, levels).map_err(TakeError::Write)?;
        let samples = levels.len().checked_div(self.channels).unwrap_or(0);
        self.written = self.written.saturating_add(samples as u64);
        Ok(())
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
        let (num, den) = self.period.parts();
        i64::try_from(u128::from(sample) * u128::from(num) / u128::from(den.max(1))).unwrap_or(i64::MAX)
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

/// The lane of the levels.
fn lane_def(lane: &Lane<'_>, period: Ratio64) -> Result<TrackDefOwned, TakeError> {
    let channels = u16::try_from(lane.channels.len()).ok().and_then(NonZeroU16::new).ok_or(TakeError::Shape)?;
    let shape = SeriesTrack {
        label: &lane_label(lane.analyzer, lane.channels),
        dimensions: &[(DEVICE_DIMENSION, lane.role)],
        channels,
        element: Element::Bool,
        rate: NonZeroU32::MIN,
        scale: Magnitude::ONE,
    };
    let mut def = shape.def(LANE.get(), CLOCK, NANOS_A_SECOND);
    // a rate that is no whole number of hertz has a period all the same
    if let TrackKindOwned::Series(grid) = &mut def.kind {
        grid.period = period;
    }
    Ok(def)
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
