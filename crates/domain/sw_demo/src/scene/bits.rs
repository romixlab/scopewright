//! Scene 1's writer: the word on 8 bit lanes, recorded live, the whole word at most.

use super::{NONCE, RECORD};
use crate::DemoError;
use crate::bits::{self, SAMPLE_CLOCK, WORD_SAMPLES};
use core::num::NonZeroU16;
use sw_capture::eventfull_store::{SeriesWriter, StoreError};
use sw_capture::{Capture, Captures, SeriesTrack, SessionClock, Tick, TrackHints, TrackId};
use ww_si::units::Sample;
use ww_si::{Count, Magnitude, Micros};
use ww_tape::Element;

/// The label of scene 1's track, which its lane shows.
pub const GPIO_LABEL: &str = "GPIO port";

/// The shape of scene 1's track: one bool per row of the font, at the bit generator's clock.
const GPIO: SeriesTrack<'static> = SeriesTrack {
    label: GPIO_LABEL,
    dimensions: &[],
    channels: NonZeroU16::new(crate::font::ROWS as u16).expect("8 rows"),
    element: Element::Bool,
    rate: SAMPLE_CLOCK,
    scale: Magnitude::ONE,
};

/// The scene shown: its store, and its run, open until the scene ends so the timeline shows it as it was written.
pub(crate) struct Scene {
    /// The run and the track's writer; dropped before the store.
    writing: (Capture, SeriesWriter),
    pub(crate) captures: Captures,
    /// The scene's track, whose lane the view shows.
    pub(crate) track: TrackId,
    /// Samples written, on every lane.
    pub(crate) written: Count<Sample, u64>,
    /// Frames of the next write, kept to spare an allocation each step.
    frames: Vec<bool>,
}

impl Scene {
    /// Scene 1 in a store of its own, its track added, nothing written yet.
    pub(crate) fn bits() -> Result<Self, DemoError> {
        let captures = Captures::in_memory(SessionClock::new(RECORD, Tick(0)))?;
        let mut capture = captures.begin(NONCE)?;
        let (track, writer) = capture.add_series(&GPIO, Tick(0), TrackHints::default())?;
        Ok(Self {
            captures,
            track,
            writing: (capture, writer),
            written: Count::new(0),
            frames: Vec::new(),
        })
    }

    /// Writes the samples up to `into` the scene, the word at most.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), StoreError> {
        let due = Count::new(samples_in(into).get().min(WORD_SAMPLES.get()));
        if due.get() > self.written.get() {
            self.frames.clear();
            bits::push_frames(self.written, due, &mut self.frames);
            self.writing.1.push_samples(&self.frames)?;
            self.written = due;
        }
        Ok(())
    }
}

/// Samples of the bit clock in `into`, rounded down.
fn samples_in(into: Micros<u32>) -> Count<Sample, u64> {
    Count::new(u64::from(into.get()) * u64::from(SAMPLE_CLOCK.get()) / 1_000_000)
}

