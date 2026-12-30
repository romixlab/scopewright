//! How a spectrum is computed: the points of its FFT and the window of its frames.

use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Sample;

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
