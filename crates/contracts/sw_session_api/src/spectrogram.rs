//! The spectrogram of a series track (TL-10): its settings, and what `session.analyses.list` lists of it.

use crate::JobId;
use sw_api_types::{TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Sample;

/// Most spectrograms a session keeps: a part per run of each analysed lane (TL-244).
pub const SPECTROGRAMS_MAX: usize = 64;
/// Fewest points of a spectrogram's FFT.
pub const FFT_MIN: Count<Sample, u32> = Count::new(64);
/// Most points of a spectrogram's FFT.
pub const FFT_MAX: Count<Sample, u32> = Count::new(8_388_608);

/// The window each frame of a spectrogram is weighed by.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq, Hash),
    ww_repr = u4
)]
pub enum SpectrumWindow {
    /// Every coefficient 1: the narrowest peaks, sidelobes at -13 dB.
    Rectangular,
    /// Hann: sidelobes at -31 dB.
    Hann,
    /// Four-term Blackman-Harris: wider peaks, sidelobes under -92 dB.
    BlackmanHarris,
}

/// What computes a spectrogram's time steps.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq, Hash),
    ww_repr = u4
)]
pub enum SpectrumEngine {
    /// rustfft with SIMD: fast, its last bits depend on the CPU.
    RustFft,
    /// The same bits on every platform, slower.
    Exact,
}

/// How a spectrogram is computed: frames of `fft` samples of channel `channel`, each `fft - overlap` after the one
/// before.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct SpectrogramSettings {
    /// Points of the FFT, a power of two from [FFT_MIN] to [FFT_MAX]: `fft / 2 + 1` frequency bins.
    pub fft: Count<Sample, u32>,
    /// The window each frame is weighed by.
    pub window: SpectrumWindow,
    /// Samples a frame shares with the one before, under `fft`.
    pub overlap: Count<Sample, u32>,
    /// What computes the frames.
    pub engine: SpectrumEngine,
    /// The input's channel read, from 0; a sound of several channels takes one at a time (TL-284).
    pub channel: u32,
}

impl SpectrogramSettings {
    /// The settings a new spectrogram starts with: 4096 points, Hann, overlap of three quarters, rustfft, channel 0.
    pub const DEFAULT: Self = Self {
        fft: Count::new(4096),
        window: SpectrumWindow::Hann,
        overlap: Count::new(3072),
        engine: SpectrumEngine::RustFft,
        channel: 0,
    };

    /// Why the settings are refused; `None` when they are taken.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        let fft = self.fft.get();
        if !fft.is_power_of_two() || fft < FFT_MIN.get() || fft > FFT_MAX.get() {
            return Some("the FFT is a power of two from 64 to 8388608 points");
        }
        if self.overlap.get() >= fft {
            return Some("frames overlap by less than the FFT's points");
        }
        if matches!(self.window, SpectrumWindow::Unknown(_)) || matches!(self.engine, SpectrumEngine::Unknown(_)) {
            return Some("a window or engine of a newer Scopewright");
        }
        None
    }
}

/// A spectrogram of the session: its input, its settings and the job that computes it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SpectrogramInfo {
    /// The sound track it is of.
    pub input: TrackRef,
    /// Which of the spectrogram result lanes of `input`'s track it is a part of (TL-249).
    pub lane: crate::ResultLane,
    /// How it is computed.
    pub settings: SpectrogramSettings,
    /// The job that computes it: `session.jobs.one` tells how far it got. `None` for a spectrogram found again in an
    /// opened project.
    pub job: Option<JobId>,
    /// Time steps written so far: samples of its grid track.
    pub steps: Count<Sample, u64>,
    /// The span of session time it reads alone, a span analysis's (TL-255): its lane covers that span and no more.
    /// `None` for one over every run whole.
    pub span: Option<TimeRange>,
    /// Its heat-map track, added with the first time step. Its `tape` is the spectrogram's own run, which
    /// `session.tapes.list` does not list.
    pub output: TrackRef,
}
