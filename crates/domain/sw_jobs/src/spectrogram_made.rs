//! What a stored spectrogram was computed from and with, read from its run. The browser computes none, but reads those of a
//! project it opens (FILE-15).

use sw_analyses_api::{ResultLane, SpectrogramSettings, SpectrumEngine};
use sw_api_types::{RunId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_producers::recorded;
use sw_session_api::SpectrumWindow;
use sw_sound::{EngineKind, WindowKind};
use ww_si::Count;

/// The series the spectrogram run `run` of `store` is computed from, and with what; `None` for another run.
pub fn computed(store: &Store, run: RunId) -> Option<(TrackRef, SpectrogramSettings)> {
    let ((run, track), settings) = recorded::input_of::<sw_sound::SpectrogramSettings>(store, run, sw_sound::SPECTROGRAM_PRODUCER)?;
    wire(settings).map(|(_lane, settings)| (TrackRef { run, track }, settings))
}

/// The wire's settings for those of the producer and the result lane their instance names; `None` for those
/// the producer does not make or the wire refuses. How
/// the grid stores its cells (tiles, precision, overviews) is left aside: a project saved before eventfull's compact
/// form (its AX-26) keeps its recipe.
pub(crate) fn wire(settings: sw_sound::SpectrogramSettings) -> Option<(ResultLane, SpectrogramSettings)> {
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
    let stft = settings.overlap == 0;
    let overlap = settings.fft.checked_sub(settings.step).filter(|_| stft && settings.step > 0)?;
    let wire = SpectrogramSettings {
        fft: Count::new(settings.fft),
        window,
        overlap: Count::new(overlap),
        engine,
        channel: settings.channel,
    };
    wire.refused().is_none().then_some((ResultLane(settings.instance), wire))
}
