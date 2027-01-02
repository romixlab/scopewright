//! A stream written as a run that is seen while it grows: one lane of all its channels, and the mark of how it was taken.
//!
//! A capture's writer goes through an import, which nothing shows until its end. This one writes as a recording does.

use crate::Lane;
use crate::bank::{Channels, Turns, channels_of, lane_def, pieces};
use crate::rate::{period, tick};
use core::fmt;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::eventfull_store::{BankChain, BankOptions, BankWriter, EventsWriter, StoreError};
use sw_capture::{Capture, CaptureError, Captures, ClockKey, DEVICE_DIMENSION, EventsTrack, FactRef, RunId, Tick, TickSpan, TrackId};
use sw_items::ITEMS;
use sw_items::logic::{ANALYZER_DIMENSION, LOGIC_MARK_LABEL, LOGIC_MARK_PATH, LogicMarkOwned, LogicTakeOwned, LogicWhatOwned};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::exact_units::Ratio64;
use ww_si::units::Sample;
use ww_si::{Count, Index, Nanos};
use ww_tape::levels::{GapCause, Planes};
use ww_tape::{TrackDefOwned, TrackRepeat};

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
    bank: BankWriter,
    turns: Turns,
    marks: EventsWriter,
    tracks: Vec<TrackId>,
    clock: ClockKey,
    open: FactRef,
    start: i64,
    channels: Channels,
    /// The time from one sample to the next, in nanoseconds.
    period: Ratio64,
    /// The first sample written.
    first: Option<u64>,
    /// The sample after the last written.
    next: u64,
    written: u64,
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
        let channels = channels_of(lane).ok_or(StreamError::Shape)?;
        let mut capture = captures.begin_file(nonce, clock, None)?;
        let run = capture.id();
        let shown = add_tracks(&mut capture, lane).and_then(|(bank, marks, tracks)| {
            let open = captures.show_open(run, &tracks, (clock, Tick(0)))?;
            Ok((bank, marks, tracks, open))
        });
        match shown {
            Ok((bank, marks, tracks, open)) => Ok(Self {
                capture,
                bank,
                turns: Turns::new(channels),
                marks,
                tracks,
                clock,
                open,
                start: lane.start.raw(),
                channels,
                period,
                first: None,
                next: 0,
                written: 0,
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

    /// Writes `levels`, whole samples of all channels from the sample `first` on. Where the last ones ended before it, the
    /// lane has a gap.
    ///
    /// # Errors
    ///
    /// [StreamError::Store] when the store or the disk takes no more.
    pub fn push(&mut self, first: Index<Sample, u64>, levels: &[bool]) -> Result<(), StreamError> {
        if first.get() != self.next {
            // before the first sample, it says where the lane begins
            self.bank.restart(Tick(tick(self.period, first.get())), GapCause::LOST)?;
            self.turns.lose();
        }
        self.next = first.get();
        for piece in pieces(levels, self.channels) {
            self.push_piece(piece)?;
            self.first.get_or_insert(first.get());
        }
        Ok(())
    }

    /// Writes `levels`, samples from [Self::next] on, and that all of them are in.
    fn push_piece(&mut self, levels: &[bool]) -> Result<(), StoreError> {
        let (first, period) = (self.next, self.period);
        for signal in 0..self.channels.get() {
            let (ticks, words) = self.turns.of(Index::new(signal), levels, |at| tick(period, first.saturating_add(at)));
            if !ticks.is_empty() {
                self.bank.push(signal, ticks, Planes::of_value(words))?;
            }
        }
        let samples = levels.len().checked_div(self.channels.get() as usize).unwrap_or(0) as u64;
        self.next = first.saturating_add(samples);
        self.written = self.written.saturating_add(samples);
        self.bank.advance(Tick(tick(period, self.next)))
    }

    /// Ends the run with the mark of what it was set to, `take`, over its samples. The run is there also where that fails.
    pub fn end(mut self, take: LogicTakeOwned) -> (StreamRun, Result<(), StreamError>) {
        let first = tick(self.period, self.first.unwrap_or(0));
        let end = tick(self.period, self.next).max(first);
        let marked = self.mark((first, end), take);
        let Self { capture, bank, marks, tracks, clock, open, .. } = self;
        let run = capture.id();
        drop((bank, marks));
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
fn add_tracks(capture: &mut Capture, lane: &Lane<'_>) -> Result<(BankWriter, EventsWriter, Vec<TrackId>), StreamError> {
    capture.carry(&ITEMS)?;
    let (writer, clock) = capture.writer();
    let levels = lane_def(lane, (writer.next_track_number()?, clock.get())).ok_or(StreamError::Shape)?;
    let is_ruled = capture.has_rule(&levels);
    let chain = if is_ruled { BankChain::Pieces } else { BankChain::Own };
    let (writer, _) = capture.writer();
    let bank = writer.add_bank_track(&levels, Tick(0), BankOptions { chain, ..BankOptions::default() })?;
    let taken = marks_def(lane, (writer.next_track_number()?, clock.get()));
    let marks = writer.add_events_track(&taken)?;
    if is_ruled {
        capture.keep_by_rule(&levels)?;
    }
    Ok((bank, marks, vec![track_def_id(&levels), track_def_id(&taken)]))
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
