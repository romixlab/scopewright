//! A stream written as a run that is seen while it grows: one lane of all its channels, and the mark of how it was taken.
//!
//! A capture's writer goes through an import, which nothing shows until its end. This one writes as a recording does.

use crate::rate::period;
use crate::{Lane, lane_label};
use core::fmt;
use core::num::{NonZeroU16, NonZeroU32};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::eventfull_store::{EventsWriter, SeriesChain, SeriesWriter, StoreError};
use sw_capture::{
    Capture, CaptureError, Captures, ClockKey, DEVICE_DIMENSION, EventsTrack, FactRef, RunId, SeriesTrack, Tick, TickSpan, TrackId,
};
use sw_items::ITEMS;
use sw_items::logic::{ANALYZER_DIMENSION, LOGIC_MARK_LABEL, LOGIC_MARK_PATH, LogicMarkOwned, LogicTakeOwned, LogicWhatOwned};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::exact_units::Ratio64;
use ww_si::units::{Item, Sample};
use ww_si::{Count, Index, Magnitude, Nanos};
use ww_tape::{Element, TrackDefOwned, TrackKindOwned, TrackRepeat};

/// The nanoseconds of a second.
const NANOS_A_SECOND: Ratio64 = Ratio64::int(1_000_000_000).expect("above zero");

/// Why a stream is not written.
#[derive(Debug)]
pub enum StreamError {
    /// The lane has no channel, or a rate no time is counted with.
    Shape,
    /// The store, or the disk, takes no more.
    Store(CaptureError),
    /// The mark does not encode.
    Encode(ww_api::shrink_wrap::Error),
}

impl fmt::Display for StreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape => f.write_str("the stream has no channel, or no rate"),
            Self::Store(error) => write!(f, "the stream is not stored: {error}"),
            Self::Encode(error) => write!(f, "the mark of the stream does not encode: {error}"),
        }
    }
}

impl core::error::Error for StreamError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Shape => None,
            Self::Store(error) => Some(error),
            Self::Encode(error) => Some(error),
        }
    }
}

impl From<CaptureError> for StreamError {
    fn from(error: CaptureError) -> Self {
        Self::Store(error)
    }
}

impl From<StoreError> for StreamError {
    fn from(error: StoreError) -> Self {
        Self::Store(error.into())
    }
}

/// How long `samples` samples last at `rate`; the longest time for a rate no time is counted with.
#[must_use]
pub fn length(rate: Ratio64, samples: Count<Sample, u64>) -> Nanos<i64> {
    period(rate).map_or(Nanos::new(i64::MAX), |period| Nanos::new(tick(period, samples.get())))
}

/// The tick of the sample `sample`, from whole numbers, so that no rounding adds up.
fn tick(period: Ratio64, sample: u64) -> i64 {
    let (num, den) = period.parts();
    let ticks = u128::from(sample).saturating_mul(u128::from(num)) / u128::from(den.max(1));
    i64::try_from(ticks).unwrap_or(i64::MAX)
}

/// The run of a stream that ended, for the tape it goes on.
#[derive(Debug)]
pub struct StreamRun {
    /// The run, closed.
    pub run: RunId,
    /// Its lane and its marks.
    pub tracks: Vec<TrackId>,
    /// The clock it counts on.
    pub clock: ClockKey,
    /// What it was written over, on its clock.
    pub span: TickSpan,
    /// The put that showed it while it grew: to withdraw once it is on a tape.
    pub open: FactRef,
}

/// Writes one stream, which shows on the timeline from its beginning on.
pub struct StreamWriter {
    capture: Capture,
    series: SeriesWriter,
    marks: EventsWriter,
    tracks: Vec<TrackId>,
    clock: ClockKey,
    open: FactRef,
    start: i64,
    channels: usize,
    /// The time from one sample to the next, in nanoseconds.
    period: Ratio64,
    /// The first sample written.
    first: Option<u64>,
    /// The sample after the last written.
    next: u64,
    written: u64,
    gaps: u64,
}

impl StreamWriter {
    /// Begins the run of nonce `nonce` in `captures` for `lane`, and shows it. The lane starts at the sample 0.
    ///
    /// # Errors
    ///
    /// [StreamError] when the lane has no channel or the store refuses; nothing of the run stays then.
    pub fn begin(captures: &Captures, nonce: u64, lane: &Lane<'_>) -> Result<Self, StreamError> {
        let period = period(lane.rate).ok_or(StreamError::Shape)?;
        let clock = captures.file_clock(nonce);
        captures.place_file(clock, Tick(lane.start.raw()))?;
        let begun = Self::shown(captures, (nonce, clock), lane, period);
        if begun.is_err() {
            // the first error says why; a place that stays harms nothing
            captures.unplace_file(clock).ok();
        }
        begun
    }

    fn shown(captures: &Captures, (nonce, clock): (u64, ClockKey), lane: &Lane<'_>, period: Ratio64) -> Result<Self, StreamError> {
        let mut capture = captures.begin_file(nonce, clock, None)?;
        let run = capture.id();
        let shown = add_tracks(&mut capture, lane, period).and_then(|(series, marks, tracks)| {
            let open = captures.show_open(run, &tracks, (clock, Tick(0)))?;
            Ok((series, marks, tracks, open))
        });
        match shown {
            Ok((series, marks, tracks, open)) => Ok(Self {
                capture,
                series,
                marks,
                tracks,
                clock,
                open,
                start: lane.start.raw(),
                channels: lane.channels.len(),
                period,
                first: None,
                next: 0,
                written: 0,
                gaps: 0,
            }),
            Err(error) => {
                drop(capture);
                captures.drop_run(run).ok();
                Err(error)
            }
        }
    }

    /// The samples written so far.
    #[must_use]
    pub fn written(&self) -> Count<Sample, u64> {
        Count::new(self.written)
    }

    /// The gaps between them.
    #[must_use]
    pub fn gaps(&self) -> Count<Item, u64> {
        Count::new(self.gaps)
    }

    /// Writes `levels`, whole samples of all channels from the sample `first` on. Where the last ones ended before it, the
    /// lane has a gap.
    ///
    /// # Errors
    ///
    /// [StreamError::Store] when the store or the disk takes no more.
    pub fn push(&mut self, first: Index<Sample, u64>, levels: &[bool]) -> Result<(), StreamError> {
        if first.get() != self.next {
            self.series.gap(Tick(tick(self.period, first.get())))?;
            // before the first sample, it only says where the lane begins
            self.gaps = self.gaps.saturating_add(u64::from(self.first.is_some()));
        }
        self.series.push_samples(levels)?;
        let samples = levels.len().checked_div(self.channels).unwrap_or(0) as u64;
        self.first.get_or_insert(first.get());
        self.next = first.get().saturating_add(samples);
        self.written = self.written.saturating_add(samples);
        Ok(())
    }

    /// Ends the run with the mark of what it was set to, `take`, over its samples. The run is there also where that fails.
    pub fn end(mut self, take: LogicTakeOwned) -> (StreamRun, Result<(), StreamError>) {
        let first = tick(self.period, self.first.unwrap_or(0));
        let end = tick(self.period, self.next).max(first);
        let marked = self.mark((first, end), take);
        let Self { capture, series, marks, tracks, clock, open, .. } = self;
        let run = capture.id();
        drop((series, marks));
        let closed = capture.close().map_err(StreamError::from);
        let span = TickSpan::new(Tick(first), Tick(end)).expect("the end is not before the first");
        (StreamRun { run, tracks, clock, span, open }, marked.and(closed))
    }

    fn mark(&mut self, (start, end): (i64, i64), take: LogicTakeOwned) -> Result<(), StreamError> {
        let time = |tick: i64| Nanos::new(self.start.saturating_add(tick));
        let mark = LogicMarkOwned {
            start: time(start),
            end: time(end),
            what: LogicWhatOwned::Taken(take),
        };
        let payload = mark.to_ww_bytes_owned().map_err(StreamError::Encode)?;
        self.marks.push(Tick(start), Tick(end), 0, &payload)?;
        Ok(())
    }
}

/// Adds the lane and the track of marks to `capture`.
fn add_tracks(
    capture: &mut Capture,
    lane: &Lane<'_>,
    period: Ratio64,
) -> Result<(SeriesWriter, EventsWriter, Vec<TrackId>), StreamError> {
    capture.carry(&ITEMS)?;
    let (writer, clock) = capture.writer();
    let levels = lane_def(lane, period, (writer.next_track_number()?, clock.get()))?;
    let series = writer.add_series_track(&levels, Tick(0), None, SeriesChain::Own)?;
    let taken = marks_def(lane, (writer.next_track_number()?, clock.get()));
    let marks = writer.add_events_track(&taken)?;
    Ok((series, marks, vec![track_def_id(&levels), track_def_id(&taken)]))
}

/// The lane of the levels, the one that a capture of the same channels has.
fn lane_def(lane: &Lane<'_>, period: Ratio64, (number, clock): (u32, u32)) -> Result<TrackDefOwned, StreamError> {
    let channels = u16::try_from(lane.channels.len()).ok().and_then(NonZeroU16::new).ok_or(StreamError::Shape)?;
    let shape = SeriesTrack {
        label: &lane_label(lane.analyzer, lane.channels),
        dimensions: &[(DEVICE_DIMENSION, lane.role)],
        channels,
        element: Element::Bool,
        rate: NonZeroU32::MIN,
        scale: Magnitude::ONE,
    };
    let mut def = shape.def(number, clock, NANOS_A_SECOND);
    // a rate that is no whole number of hertz has a period all the same
    if let TrackKindOwned::Series(grid) = &mut def.kind {
        grid.period = period;
    }
    Ok(def)
}

/// The track of the marks, the one of the captures.
fn marks_def(lane: &Lane<'_>, (number, clock): (u32, u32)) -> TrackDefOwned {
    let shape = EventsTrack {
        label: LOGIC_MARK_LABEL,
        dimensions: &[(ANALYZER_DIMENSION, lane.analyzer), (DEVICE_DIMENSION, lane.role)],
        item_crate: ITEMS.version,
        item_path: LOGIC_MARK_PATH,
        item_wire: ITEMS.wire,
        spans: true,
    };
    shape.def((number, clock), TrackRepeat::Stream, ITEMS.hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rate::exact;
    use ww_si::Hertz;

    #[test]
    fn a_long_stream_keeps_its_time() {
        let rate = exact(Hertz::mega(48_u32)).expect("a rate");
        // 20.83 ns each: a period rounded to 21 ns would be 0.8 % off
        assert_eq!(length(rate, Count::new(48_000_000 * 3_600)), Nanos::new(3_600_000_000_000));
        assert_eq!(length(rate, Count::new(1)), Nanos::new(20));
        assert_eq!(length(rate, Count::new(u64::MAX)), Nanos::new(i64::MAX));
    }
}
