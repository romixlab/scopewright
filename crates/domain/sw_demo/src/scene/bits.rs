//! Scene 1's writer: the word on 8 bit lanes, recorded live, the whole word at most.

use super::{NONCE, RECORD, Writer};
use crate::DemoError;
use crate::bits::{self, SAMPLE_CLOCK, WORD_SAMPLES};
use core::num::NonZeroU16;
use sw_capture::eventfull_store::{SeriesWriter, StoreError};
use sw_capture::{Capture, CaptureError, Captures, SeriesTrack, Tick, TrackId};
use sw_session_clock::SessionClock;
use ww_si::units::Sample;
use ww_si::{Count, Magnitude, Micros};
use ww_tape::Element;

/// The label of scene 1's track, which its lane shows.
pub const GPIO_LABEL: &str = "GPIO port";

/// How long the word records: every sample of it, about 6.1 s, rounded up.
pub(crate) const RECORDING: Micros<u32> = Micros::new((WORD_SAMPLES.get() * 1_000_000).div_ceil(SAMPLE_CLOCK.get() as u64) as u32);

/// The shape of scene 1's track: one bool per row of the font, at the bit generator's clock.
const GPIO: SeriesTrack<'static> = SeriesTrack {
    label: GPIO_LABEL,
    dimensions: &[],
    channels: NonZeroU16::new(crate::font::ROWS as u16).expect("8 rows"),
    element: Element::Bool,
    rate: SAMPLE_CLOCK,
    scale: Magnitude::ONE,
};

/// Scenes 1 and 2 in a store of their own: the word's run and its track.
pub(crate) struct Bits {
    /// The run and the word's writer; dropped before the store.
    writing: (Capture, Word),
    pub(crate) captures: Captures,
    /// The word's track.
    pub(crate) track: TrackId,
}

impl Bits {
    /// Scene 1 in a store of its own, its track added, nothing written yet.
    pub(crate) fn begin() -> Result<Self, DemoError> {
        let captures = Captures::in_memory(SessionClock::new(RECORD, Tick(0)))?;
        let mut capture = captures.begin(NONCE)?;
        let (track, word) = Word::add(&mut capture)?;
        Ok(Self { captures, track, writing: (capture, word) })
    }

    /// Writes the samples up to `into` the scene, the word at most.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), StoreError> {
        self.writing.1.record(into)
    }

    /// Samples written, on every lane.
    pub(crate) fn written(&self) -> Count<Sample, u64> {
        self.writing.1.written
    }
}

/// The word's track being written, from its tick 0.
pub(crate) struct Word {
    writer: SeriesWriter,
    /// Samples written, on every lane.
    written: Count<Sample, u64>,
    /// Frames of the next write, kept to spare an allocation each step.
    frames: Vec<bool>,
}

impl Writer for Word {
    type Tracks = TrackId;

    fn add(capture: &mut Capture) -> Result<(TrackId, Self), CaptureError> {
        super::series(capture, &GPIO, |writer| Self { writer, written: Count::new(0), frames: Vec::new() })
    }

    fn whole(mut self) -> Result<(), StoreError> {
        self.record(RECORDING)?;
        self.writer.seal()
    }
}

impl Word {
    /// Writes the samples up to `into` the scene, the word at most.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), StoreError> {
        let due = Count::new(samples_in(into).get().min(WORD_SAMPLES.get()));
        if due.get() > self.written.get() {
            self.frames.clear();
            bits::push_frames(self.written, due, &mut self.frames);
            self.writer.push_samples(&self.frames)?;
            self.written = due;
        }
        Ok(())
    }
}

/// Samples of the bit clock in `into`, rounded down.
fn samples_in(into: Micros<u32>) -> Count<Sample, u64> {
    Count::new(u64::from(into.get()) * u64::from(SAMPLE_CLOCK.get()) / 1_000_000)
}
