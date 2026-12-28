//! How the Spectrum view computes and draws, as a layout saves it.

use serde::{Deserialize, Serialize};
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Sample;
use sw_jobs::spectrogram::FFT_SIZES;
use sw_sound::{Frequency, SpectrumSettings, WindowKind};

/// Most limits a view draws.
pub(super) const LIMITS_MAX: usize = 16;
/// What a sine of full scale reads as a mean square, in dB, the other way round.
const SINE: f64 = 3.010_299_956_639_812;

/// The FFT's size, one of [FFT_SIZES]: finer in frequency as it grows, and the span must hold one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
pub(super) struct FftSize(Count<Sample, u32>);

impl FftSize {
    /// Every size, in order.
    pub(super) fn all() -> impl Iterator<Item = Self> {
        FFT_SIZES.into_iter().map(Self)
    }

    /// The points.
    pub(super) const fn points(self) -> Count<Sample, u32> {
        self.0
    }
}

impl Default for FftSize {
    fn default() -> Self {
        Self(SpectrumSettings::default().fft)
    }
}

impl From<u32> for FftSize {
    /// The size of `points`; the default for one not offered, as a changed layout may hold.
    fn from(points: u32) -> Self {
        Self::all().find(|size| size.0.get() == points).unwrap_or_default()
    }
}

impl From<FftSize> for u32 {
    fn from(size: FftSize) -> Self {
        size.0.get()
    }
}

/// The windows the view offers, as a layout saves them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Window {
    #[default]
    Hann,
    BlackmanHarris,
    Rectangular,
}

impl Window {
    /// Every window, in order.
    pub(super) const ALL: [Self; 3] = [Self::Hann, Self::BlackmanHarris, Self::Rectangular];

    /// The engine's window.
    const fn kind(self) -> WindowKind {
        match self {
            Self::Hann => WindowKind::Hann,
            Self::BlackmanHarris => WindowKind::BlackmanHarris,
            Self::Rectangular => WindowKind::Rectangular,
        }
    }

    /// Its name.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Hann => "Hann",
            Self::BlackmanHarris => "Blackman-Harris",
            Self::Rectangular => "Rectangular",
        }
    }

    /// What it does.
    pub(super) const fn hover(self) -> &'static str {
        match self {
            Self::Hann => "Sidelobes at -31 dB: a fair trade of peak width against leakage",
            Self::BlackmanHarris => "Sidelobes at -92 dB: weak tones beside strong ones, with wider peaks",
            Self::Rectangular => "No weighing: the narrowest peaks, sidelobes at -13 dB",
        }
    }
}

/// The unit of a level on a scale of one's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum OwnUnit {
    #[default]
    DbV,
    DbU,
    DbM,
    DbSpl,
}

impl OwnUnit {
    /// Every unit, in order.
    pub(super) const ALL: [Self; 4] = [Self::DbV, Self::DbU, Self::DbM, Self::DbSpl];

    /// Its symbol.
    pub(super) const fn symbol(self) -> &'static str {
        match self {
            Self::DbV => "dBV",
            Self::DbU => "dBu",
            Self::DbM => "dBm",
            Self::DbSpl => "dB SPL",
        }
    }

    /// What 0 of it is.
    // spirit-level: allow(near-duplicate-fns) a sentence per unit for its tooltip; `symbol` is what stands after a level
    pub(super) const fn hover(self) -> &'static str {
        match self {
            Self::DbV => "0 dBV is 1 V, root mean square",
            Self::DbU => "0 dBu is 0.775 V, root mean square",
            Self::DbM => "0 dBm is 1 mW",
            Self::DbSpl => "0 dB SPL is a sound pressure of 20 µPa, root mean square",
        }
    }
}

/// What a level of 0 dB is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) enum Reference {
    /// A mean square of 1 at full scale: a full-scale sine reads -3 dB.
    #[default]
    FullScale,
    /// A sine of full scale.
    Sine,
    /// The fundamental, whole.
    Carrier,
    /// A mean square of 1 at full scale in 1 Hz: the density of noise, the same for every FFT.
    Density,
    /// A scale of one's own: what a sine of full scale reads.
    Own { unit: OwnUnit, sine: f64 },
}

impl Reference {
    /// Its name in the menu.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::FullScale => "dBFS, mean square",
            Self::Sine => "dBFS, sine",
            Self::Carrier => "dBc",
            Self::Density => "dBFS/Hz",
            Self::Own { .. } => "Calibrated",
        }
    }

    /// What it means.
    // spirit-level: allow(near-duplicate-fns) a sentence per reference for its tooltip; `name` is its entry in the menu
    pub(super) const fn hover(self) -> &'static str {
        match self {
            Self::FullScale => "0 dB is a mean square of 1 at full scale, as in a spectrogram: a full-scale sine reads -3 dB",
            Self::Sine => "0 dB is a sine of full scale, as audio meters read it",
            Self::Carrier => "0 dB is the fundamental: harmonics and noise read as they stand below it",
            Self::Density => "The power in 1 Hz: noise reads the same with every size of the FFT; a tone does not",
            Self::Own { .. } => "A unit of the world outside: you say what a full-scale sine is there",
        }
    }

    /// The unit of its levels.
    pub(super) const fn unit(self) -> &'static str {
        match self {
            Self::FullScale | Self::Sine => "dBFS",
            Self::Carrier => "dBc",
            Self::Density => "dBFS/Hz",
            Self::Own { unit, .. } => unit.symbol(),
        }
    }

    /// The decibels to add to the level of a bin `bin_width` hertz wide whose fundamental is `carrier` dB at full scale.
    pub(super) fn offset(self, bin_width: f64, carrier: Option<f64>) -> f64 {
        match self {
            Self::FullScale => 0.0,
            Self::Sine => SINE,
            Self::Carrier => -carrier.unwrap_or(0.0),
            Self::Density => -10.0 * bin_width.log10(),
            Self::Own { sine, .. } => sine + SINE,
        }
    }

    /// The reference of a tone's whole power: a density has none.
    pub(super) const fn of_tones(self) -> Self {
        match self {
            Self::Density => Self::FullScale,
            other => other,
        }
    }
}

/// A line the level should stay under, between two frequencies.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Limit {
    /// From where to where, in hertz.
    pub(super) between: [f64; 2],
    /// The level, on the axis as it is shown.
    pub(super) level: f64,
}

/// How the view computes and draws: saved with the layout.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Look {
    /// The FFT's size.
    pub(super) fft: FftSize,
    /// The window of each frame.
    pub(super) window: Window,
    /// Whether frequency runs on a log axis.
    pub(super) log_frequency: bool,
    /// Whether the view keeps the span shown instead of following the timeline.
    pub(super) hold: bool,
    /// Whether it shows the newest samples instead of the selection.
    pub(super) live: bool,
    /// Whether the average of what it showed live is drawn too.
    pub(super) average: bool,
    /// Whether the highest level each bin had is drawn too.
    pub(super) highest: bool,
    /// Whether the tones are neither marked nor listed.
    pub(super) no_peaks: bool,
    /// What 0 dB is.
    pub(super) reference: Reference,
    /// The channel whose tones are listed.
    pub(super) channel: usize,
    /// The frequency of the tone chosen as the fundamental, in hertz; `None` for the strongest.
    pub(super) fundamental: Option<f64>,
    /// Where the cursors A and B are, in hertz.
    pub(super) cursors: [Option<f64>; 2],
    /// The limits.
    pub(super) limits: Vec<Limit>,
}

impl Look {
    /// The settings of its computation.
    pub(super) fn settings(&self) -> SpectrumSettings {
        SpectrumSettings {
            fft: self.fft.points(),
            window: self.window.kind(),
            ..SpectrumSettings::default()
        }
    }

    /// The fundamental chosen.
    pub(super) fn chosen_fundamental(&self) -> Option<Frequency> {
        self.fundamental.map(Frequency::of)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_keeps_an_offered_fft_size_and_another_becomes_the_default() {
        assert_eq!(u32::from(FftSize::from(8_388_608)), 8_388_608);
        assert_eq!(FftSize::from(5000), FftSize::default());
        assert!(FftSize::all().any(|size| size == FftSize::default()), "the default is offered");
    }

    #[test]
    fn every_reference_reads_its_own_zero() {
        // a full-scale sine is a mean square of 1/2
        let sine = -SINE;
        let reads = |reference: Reference, bin_width| sine + reference.offset(bin_width, Some(sine));
        let own = Reference::Own { unit: OwnUnit::DbV, sine: 5.2 };
        for (reference, expected) in [
            (Reference::FullScale, -SINE),
            (Reference::Sine, 0.0),
            (Reference::Carrier, 0.0),
            (own, 5.2),
        ] {
            assert!((reads(reference, 10.0) - expected).abs() < 1e-9, "{reference:?}");
        }
        assert!((Reference::Density.offset(10.0, None) + 10.0).abs() < 1e-9, "ten hertz hold ten times one");
        assert_eq!(Reference::Density.of_tones(), Reference::FullScale);
    }
}
