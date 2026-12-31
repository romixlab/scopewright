//! Scene 3's writer: a sound recorded live, then its spectrogram computed as the app computes one, painting the word.

use super::{NONCE, RECORD, Writer};
use crate::DemoError;
use crate::synth::{FFT, HOP, RATE, SOUND_SAMPLES, Synth};
use core::num::NonZeroU16;
use sw_capture::eventfull_store::{RunOptions, SeriesWriter, StoreError};
use sw_capture::{Capture, CaptureError, Captures, SeriesTrack, Tick, TickSpan, TrackId};
use sw_session_clock::SessionClock;
use sw_sound::{Spectrogram, SpectrogramSettings, SpectrogramThreads};
use ww_si::units::Sample;
use ww_si::{Count, Magnitude, Micros};
use ww_tape::Element;

/// How long the sound records: all of it, 6 s.
pub(crate) const RECORDING: Micros<u32> = Micros::new((SOUND_SAMPLES.get() * 1_000_000 / RATE.get() as u64) as u32);

/// How long its spectrogram takes to paint the word, once the sound is recorded.
const PAINT: Micros<u32> = Micros::new(2_000_000);

/// What tells the spectrogram's run from the sound's.
const SPECTROGRAM_NONCE: u64 = NONCE + 1;

/// The shape of scene 3's track: a sound as a sound file's track holds it, so the spectrogram reads it as one.
const SOUND: SeriesTrack<'static> = SeriesTrack {
    label: sw_sound::LABEL,
    dimensions: &[],
    channels: NonZeroU16::MIN,
    element: Element::F32,
    rate: RATE,
    scale: Magnitude::ONE,
};

/// Scene 3 in a store of its own: the sound's run and track, then the spectrogram's.
pub(crate) struct Sound {
    /// The spectrogram being computed, once the sound is recorded; dropped before the store.
    spectrogram: Option<Spectrogram>,
    /// The sound's run and its writer; dropped before the store.
    writing: (Capture, Voice),
    pub(crate) captures: Captures,
    /// The sound's track.
    pub(crate) track: TrackId,
    /// Samples of the sound the spectrogram read.
    read: Count<Sample, u64>,
}

impl Sound {
    /// Scene 3 in a store of its own, its sound's track added, nothing written yet.
    pub(crate) fn begin() -> Result<Self, DemoError> {
        let captures = Captures::in_memory(SessionClock::new(RECORD, Tick(0)))?;
        let mut capture = captures.begin(NONCE)?;
        let (track, voice) = Voice::add(&mut capture)?;
        Ok(Self {
            spectrogram: None,
            writing: (capture, voice),
            captures,
            track,
            read: Count::new(0),
        })
    }

    /// The spectrogram's grid track, once it is begun: the heat-map lane under the sound.
    pub(crate) fn spectrogram(&self) -> Option<TrackId> {
        Some(self.spectrogram.as_ref()?.track())
    }

    /// Writes the sound up to `into` the scene; once it is whole, the spectrogram's time steps of the part due.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), DemoError> {
        self.writing.1.record(into)?;
        match into.get().checked_sub(RECORDING.get()) {
            Some(painting) => self.paint(Micros::new(painting.min(PAINT.get()))),
            None => Ok(()),
        }
    }

    /// Computes the spectrogram of as much of the sound as `painting` into its paint is due.
    fn paint(&mut self, painting: Micros<u32>) -> Result<(), DemoError> {
        let spectrogram = match &mut self.spectrogram {
            Some(spectrogram) => spectrogram,
            None => self.spectrogram.insert(begin(&self.captures, (&self.writing.0, self.track))?),
        };
        let due = SOUND_SAMPLES.get() * u64::from(painting.get()) / u64::from(PAINT.get());
        if due > self.read.get() {
            self.read = spectrogram.step(Count::new(due - self.read.get()))?.read;
        }
        Ok(())
    }

    /// The span the view fits once the sound is recorded: all of it.
    pub(crate) fn span() -> TickSpan {
        TickSpan::new(Tick(0), Tick(i64::from(RECORDING.get()) * 1_000)).expect("the sound lasts")
    }
}

/// The sound's track being written, from its tick 0.
pub(crate) struct Voice {
    writer: SeriesWriter,
    /// Samples of the sound written.
    written: Count<Sample, u64>,
    synth: Synth,
}

impl Writer for Voice {
    type Tracks = TrackId;

    fn add(capture: &mut Capture) -> Result<(TrackId, Self), CaptureError> {
        super::series(capture, &SOUND, |writer| Self { writer, written: Count::new(0), synth: Synth::new() })
    }

    fn whole(mut self) -> Result<(), StoreError> {
        self.record(RECORDING)
    }
}

impl Voice {
    /// Writes the sound up to `into` the scene, and seals its track once it is whole.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), StoreError> {
        let due = Count::new((u64::from(into.get()) * u64::from(RATE.get()) / 1_000_000).min(SOUND_SAMPLES.get()));
        if due.get() > self.written.get() {
            self.writer.push_samples(self.synth.part((self.written, due)))?;
            self.written = due;
            if due.get() == SOUND_SAMPLES.get() {
                self.writer.seal()?;
            }
        }
        Ok(())
    }
}

/// Begins the spectrogram of the sound's track `track` of `capture`'s run in `captures` with the app's default
/// settings, computed on the calling thread.
fn begin(captures: &Captures, (capture, track): (&Capture, TrackId)) -> Result<Spectrogram, DemoError> {
    let settings = SpectrogramSettings::stft(FFT, FFT - HOP);
    let options = RunOptions { nonce: SPECTROGRAM_NONCE, ..RunOptions::deterministic() };
    let mut spectrogram = Spectrogram::begin(captures, (capture.id(), track), (settings, options), (None, SpectrogramThreads::caller()))?;
    spectrogram.show()?;
    Ok(spectrogram)
}
