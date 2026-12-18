//! `session.spectrogram`: the spectrogram of a sound track as a job (TL-10).
//!
//! The job is one of the analyses (module `analysis`): one spectrogram per sound track, read in batches, its time steps
//! shown over its grid track as they come, which the timeline draws as a heat-map lane. A project saved with one lists
//! it again when opened (TL-13): its run's record names the sound and the settings.

use crate::analysis::{self, Entry, Found, Kind, Stepped};
use crate::producer::recorded;
use crate::work::{Host, Reply, UNREAD, settings_refused};
use std::num::NonZeroUsize;
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TrackRef};
use sw_capture::eventfull_store::{Store, describe};
use sw_session_api::{JobId, SPECTROGRAMS_MAX, SessionError, SpectrogramInfo, SpectrogramSettings, SpectrumEngine, SpectrumWindow};
use sw_sound::{EngineKind, SoundError, Spectrogram, WindowKind};
use wire_weaver::call::{CallError, Error};
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_si::Count;
use ww_si::units::Sample;

/// The name of a spectrogram job's task.
pub const TASK: &str = "sw-spectrogram";
/// Samples of the sound a job reads between two looks at its stop flag: about a second at 192 kHz.
const BATCH: Count<Sample, u64> = Count::new(1 << 18);
/// Most threads one spectrogram computes on; it takes at most half the machine's.
const THREADS_MAX: usize = 8;

/// The spectrogram analysis.
pub(crate) static KIND: Kind<SpectrogramSettings> = Kind {
    path: "session.spectrogram",
    phase: "computing",
    task: TASK,
    producer: sw_sound::SPECTROGRAM_PRODUCER,
    max: SPECTROGRAMS_MAX,
    results: |work| &work.spectrograms,
    found,
};

/// A spectrogram being computed, and the time steps it wrote.
struct Computing {
    spectrogram: Spectrogram,
    steps: u64,
}

impl analysis::Producer for Computing {
    type Error = SoundError;

    fn run(&self) -> RunId {
        self.spectrogram.run()
    }

    fn written(&self) -> u64 {
        self.steps
    }

    fn step(&mut self) -> Result<Stepped, SoundError> {
        let read = self.spectrogram.step(BATCH)?;
        self.steps = read.steps;
        Ok(Stepped::of(read.read, read.total))
    }

    fn finish(self) -> Result<u64, SoundError> {
        self.spectrogram.finish().map(|()| self.steps)
    }
}

/// The spectrogram run `run` of `store` holds; `None` for another run or settings the wire cannot say.
fn found(store: &Store, run: RunId) -> Option<Found<SpectrogramSettings>> {
    let (input, settings) = recorded::input_of::<sw_sound::SpectrogramSettings>(store, run, sw_sound::SPECTROGRAM_PRODUCER)?;
    let described = store.described(run).ok()?;
    let track = described.tracks.values().next().map(describe::track_def_id)?;
    let held = store.read_run(run).ok()?;
    let steps = held.chain_of(track).grid_index(track).map_or(0, |index| index.items().end);
    Some(Found::of(input, wire(settings)?, track, steps))
}

/// Computes the spectrogram of `input` with `settings` as a job of `actor`, in place of one computed before.
pub fn start<H: Host>((session, actor): (&Arc<H>, ActorId), input: TrackRef, settings: SpectrogramSettings) -> Reply<JobId> {
    if let Some(why) = settings.refused() {
        return Err(settings_refused(why));
    }
    analysis::start(&KIND, (session, actor), (input, settings), |captures, options| {
        let begun = Spectrogram::begin(Arc::clone(captures.store()), (input.run, input.track), producer(settings), options, threads());
        let spectrogram = begun.map_err(|error| refused(&error))?;
        let track = spectrogram.output();
        Ok((Computing { spectrogram, steps: 0 }, track))
    })
}

/// Computes again the spectrogram a project's recipe names: its producer's `settings` in shrink_wrap bytes, over
/// `input`.
pub(crate) fn again<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, settings: &[u8]) -> Reply<JobId> {
    let settings = sw_sound::SpectrogramSettings::from_ww_bytes_owned(settings).ok().and_then(wire);
    start(session, input, settings.ok_or_else(|| settings_refused(UNREAD))?)
}

/// The session's spectrograms, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<SpectrogramInfo> {
    analysis::list(&KIND, session, info)
}

/// What `session.spectrograms` says of `entry`.
fn info(entry: &Entry<SpectrogramSettings>) -> SpectrogramInfo {
    SpectrogramInfo {
        input: entry.input,
        settings: entry.settings,
        job: entry.job,
        steps: Count::new(entry.written),
        output: entry.output,
    }
}

/// Drops the spectrogram of `input`: its job is cancelled and its run hidden.
pub fn drop_one<H: Host>(session: &H, input: TrackRef) -> Reply<()> {
    analysis::drop_one(&KIND, session, input)
}

/// Drops the spectrograms of the sound tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The producer's settings for those of the wire.
fn producer(settings: SpectrogramSettings) -> sw_sound::SpectrogramSettings {
    let window = match settings.window {
        SpectrumWindow::Rectangular => WindowKind::Rectangular,
        SpectrumWindow::BlackmanHarris => WindowKind::BlackmanHarris,
        SpectrumWindow::Hann | SpectrumWindow::Unknown(_) => WindowKind::Hann,
    };
    let engine = match settings.engine {
        SpectrumEngine::Exact => EngineKind::Exact,
        SpectrumEngine::RustFft | SpectrumEngine::Unknown(_) => EngineKind::RustFft,
    };
    sw_sound::SpectrogramSettings {
        window,
        engine,
        ..sw_sound::SpectrogramSettings::stft(settings.fft.get(), settings.overlap.get())
    }
}

/// The wire's settings for those of the producer; `None` for those [producer] does not make or the wire refuses. How
/// the grid stores its cells (tiles, precision, overviews) is left aside: a project saved before eventfull's compact
/// form (its AX-26) keeps its recipe.
fn wire(settings: sw_sound::SpectrogramSettings) -> Option<SpectrogramSettings> {
    let window = match settings.window {
        WindowKind::Rectangular => SpectrumWindow::Rectangular,
        WindowKind::Hann => SpectrumWindow::Hann,
        WindowKind::BlackmanHarris => SpectrumWindow::BlackmanHarris,
        WindowKind::Unknown(_) => return None,
    };
    let engine = match settings.engine {
        EngineKind::Exact => SpectrumEngine::Exact,
        EngineKind::RustFft => SpectrumEngine::RustFft,
        EngineKind::Unknown(_) => return None,
    };
    let stft = settings.overlap == 0 && settings.channel == 0;
    let overlap = settings.fft.checked_sub(settings.step).filter(|_| stft && settings.step > 0)?;
    let wire = SpectrogramSettings {
        fft: Count::new(settings.fft),
        window,
        overlap: Count::new(overlap),
        engine,
    };
    wire.refused().is_none().then_some(wire)
}

/// Threads of one spectrogram: half the machine's, at least one, at most [THREADS_MAX].
fn threads() -> NonZeroUsize {
    let machine = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    NonZeroUsize::new((machine / 2).clamp(1, THREADS_MAX)).unwrap_or(NonZeroUsize::MIN)
}

/// The answer to a spectrogram that did not begin.
fn refused(error: &SoundError) -> CallError<SessionError> {
    analysis::failed(&KIND, error);
    match error {
        SoundError::NotSound(_) | SoundError::Spectrogram(sw_sound::SpectrogramError::Input(_)) => CallError::Api(SessionError::NotSound),
        SoundError::Spectrogram(sw_sound::SpectrogramError::Settings(_)) => settings_refused("settings the producer refuses"),
        other => Error::internal(other.to_string()).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_reads_back_the_settings_it_gave_the_producer() {
        let settings = SpectrogramSettings {
            fft: Count::new(1024),
            window: SpectrumWindow::BlackmanHarris,
            overlap: Count::new(768),
            engine: SpectrumEngine::Exact,
        };
        assert_eq!(wire(producer(settings)), Some(settings), "the same settings");
        assert_eq!(wire(producer(SpectrogramSettings::DEFAULT)), Some(SpectrogramSettings::DEFAULT), "the default");
        let saved_before = sw_sound::SpectrogramSettings {
            tile_bins: 4,
            overviews: true,
            ..producer(SpectrogramSettings::DEFAULT)
        };
        assert_eq!(wire(saved_before), Some(SpectrogramSettings::DEFAULT), "a grid of the form before, same recipe");
        let welch = sw_sound::SpectrogramSettings::averaged(1024, 4096, 512);
        assert_eq!(wire(welch), None, "an average the wire cannot say");
    }
}
