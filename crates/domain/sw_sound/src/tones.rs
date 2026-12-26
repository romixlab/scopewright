//! What stands out of a spectrum (TL-291): its tones, which of them are harmonics of which, the noise floor under them,
//! and the figures of distortion and noise that follow.
//!
//! A tone is a peak well above the noise around it and above the valleys at its sides, so a strong tone's skirt gives
//! none. Its power is the sum over its main lobe, which the window spreads over a few bins: a full-scale sine reads 1/2,
//! about -3 dB, whatever the FFT's size.

use crate::spectrum::{Spectrum, SpectrumSettings};
use core::num::NonZeroUsize;
use eventfull_spectrogram::WindowKind;
use ww_si::exact_units::prefix::One;
use ww_si::exact_units::units::{Hertz, Ratio};
use ww_si::exact_units::{Fixed, MaybeNan};

/// A frequency as a spectrum gives it.
pub type Frequency = Fixed<Hertz, One, f64, MaybeNan>;
/// A mean square at full scale 1, or a ratio of two.
pub type Power = Fixed<Ratio, One, f64, MaybeNan>;

/// Most tones found of a channel: its strongest.
pub const TONES_MAX: usize = 12;
/// The highest harmonic looked for.
pub const HARMONIC_MAX: u32 = 10;
/// How far a tone stands above the noise around it, as a ratio of powers: 12 dB.
const ABOVE_FLOOR: f64 = 15.85;
/// How far it stands above the valley at each side, as a ratio of powers: 6 dB.
const ABOVE_VALLEY: f32 = 4.0;
/// How far below the strongest a tone still counts, as a ratio of powers: 140 dB. Below it the samples, computed with 24
/// bits each, give tones by their own rounding.
const WITHIN: f32 = 1e-14;
/// Local peaks looked at, the strongest first.
const CANDIDATES_MAX: usize = 256;
/// Most stretches the noise floor is taken over.
const FLOOR_PARTS_MAX: usize = 64;
/// The fewest bins of such a stretch: a tone's main lobe is far less than half of them.
const FLOOR_BINS_MIN: usize = 32;
/// How far a chosen fundamental may have moved to be the same tone, as a share of its frequency: a semitone is 6 %.
const FOLLOWED_WITHIN: f64 = 0.03;

/// What a tone is to the fundamental.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneIs {
    /// The one the harmonics are counted from.
    Fundamental,
    /// This many times the fundamental, from 2.
    Harmonic(u32),
    /// Neither.
    Other,
}

/// A tone of a spectrum.
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    /// Its frequency, between the bins by the shape of its peak.
    pub frequency: Frequency,
    /// Its power, summed over its main lobe.
    pub power: Power,
    /// The strongest bin of it.
    pub bin: usize,
    /// What it is to the fundamental.
    pub is: ToneIs,
}

/// How clean the fundamental is. Each is a ratio of powers.
#[derive(Clone, Copy, Debug)]
pub struct Figures {
    /// The harmonics found over the fundamental: the total harmonic distortion, squared. `None` where none stands out of
    /// the noise.
    pub distortion: Option<Power>,
    /// All but the fundamental and 0 Hz over the fundamental: distortion and noise.
    pub distortion_and_noise: Power,
    /// The fundamental over all but it, its harmonics and 0 Hz: the signal to noise ratio.
    pub signal_to_noise: Power,
    /// The fundamental over the next strongest tone, harmonics too: the range free of spurious tones. `None` where no
    /// other stands out of the noise.
    pub spurious_free: Option<Power>,
    /// All but the fundamental, its harmonics and 0 Hz: the noise, a mean square at full scale 1.
    pub noise: Power,
}

/// The tones of a channel of a spectrum and what lies under them.
#[derive(Clone, Debug, Default)]
pub struct Tones {
    /// The tones, by frequency; at most [TONES_MAX], the strongest and the harmonics.
    pub tones: Vec<Tone>,
    /// The noise floor, as the median bin of each of some stretches of the spectrum: the frequency of its middle and the
    /// power of a bin.
    pub floor: Vec<(Frequency, Power)>,
    /// The figures of the fundamental; `None` without a tone.
    pub figures: Option<Figures>,
}

impl Tones {
    /// The fundamental, if there is a tone.
    pub fn fundamental(&self) -> Option<&Tone> {
        self.tones.iter().find(|tone| tone.is == ToneIs::Fundamental)
    }

    /// The tones of `powers`, a channel of `spectrum` as `settings` computed it or its average or highest. The harmonics
    /// are counted from the tone at `fundamental`, or from the strongest where that is `None` or no tone is there.
    pub fn of(spectrum: &Spectrum, powers: &[f32], (settings, fundamental): (SpectrumSettings, Option<Frequency>)) -> Self {
        let lobe = lobe(settings.window);
        let floor = Floor::of(powers);
        let peaks = peaks(powers, (lobe, spectrum.zero_bin()), &floor);
        let tone = |bin: usize| Tone {
            frequency: Fixed::of(spectrum.frequency(bin) + offset(powers, bin) * spectrum.bin_width()),
            power: Fixed::of(sum(powers, around(bin, lobe, powers.len()))),
            bin,
            is: ToneIs::Other,
        };
        // the strongest first
        let mut tones: Vec<Tone> = peaks.into_iter().map(tone).collect();
        let named = name(&mut tones, (spectrum, lobe), fundamental);
        let figures = named.map(|first| figures((spectrum, powers), (&tones, first), lobe));
        tones.sort_by_key(|tone| tone.is == ToneIs::Other);
        tones.truncate(TONES_MAX);
        tones.sort_by(|a, b| a.frequency.get().total_cmp(&b.frequency.get()));
        let floor = floor.parts.iter().map(|part| (Fixed::of(spectrum.frequency(part.middle)), Fixed::of(part.power)));
        Self { tones, floor: floor.collect(), figures }
    }
}

/// The bins on each side of a tone's strongest that its main lobe covers with `window`.
const fn lobe(window: WindowKind) -> usize {
    match window {
        WindowKind::Rectangular => 1,
        WindowKind::BlackmanHarris => 4,
        WindowKind::Hann | WindowKind::Unknown(_) => 2,
    }
}

/// The bins within `lobe` of `bin`, of `len`.
fn around(bin: usize, lobe: usize, len: usize) -> core::ops::Range<usize> {
    bin.saturating_sub(lobe)..(bin + lobe + 1).min(len)
}

/// The power of the bins `range` together.
fn sum(powers: &[f32], range: core::ops::Range<usize>) -> f64 {
    powers.get(range).unwrap_or_default().iter().map(|power| f64::from(*power)).sum()
}

/// How far the top of the peak at `bin` lies from it, in bins: the top of the parabola through its level and those beside.
fn offset(powers: &[f32], bin: usize) -> f64 {
    let level = |at: Option<usize>| at.and_then(|at| powers.get(at)).map(|power| libm::log(f64::from(*power)));
    let (Some(before), Some(at), Some(after)) = (level(bin.checked_sub(1)), level(Some(bin)), level(Some(bin + 1))) else {
        return 0.0;
    };
    let offset = 0.5 * (before - after) / (before - 2.0 * at + after);
    if offset.is_finite() { offset.clamp(-0.5, 0.5) } else { 0.0 }
}

/// A stretch of the noise floor.
struct FloorPart {
    /// Its middle bin.
    middle: usize,
    /// Its median bin's power.
    power: f64,
}

/// The noise floor, which may slope as noise does.
struct Floor {
    /// Bins of a part; the last holds the rest too.
    bins: NonZeroUsize,
    parts: Vec<FloorPart>,
}

impl Floor {
    fn of(powers: &[f32]) -> Self {
        let parts = (powers.len() / FLOOR_BINS_MIN).clamp(1, FLOOR_PARTS_MAX);
        let bins = NonZeroUsize::new(powers.len() / parts).unwrap_or(NonZeroUsize::MIN);
        let mut held: Vec<f32> = Vec::new();
        let mut part = |nth: usize| {
            let from = nth * bins.get();
            let to = if nth + 1 == parts { powers.len() } else { from + bins.get() };
            held.clear();
            held.extend_from_slice(powers.get(from..to).unwrap_or_default());
            let middle = held.len() / 2;
            let power = if held.is_empty() {
                0.0
            } else {
                f64::from(*held.select_nth_unstable_by(middle, f32::total_cmp).1)
            };
            FloorPart { middle: from + middle, power }
        };
        Self { bins, parts: (0..parts).map(&mut part).collect() }
    }

    /// The floor at `bin`.
    fn at(&self, bin: usize) -> f64 {
        let nth = (bin / self.bins.get()).min(self.parts.len().saturating_sub(1));
        self.parts.get(nth).map_or(0.0, |part| part.power)
    }
}

/// The bins of the tones of `powers`, the strongest first: peaks above `floor`, each the highest within a main `lobe` and
/// above the valleys at its sides. The bins about `zero`, 0 Hz, are none.
fn peaks(powers: &[f32], (lobe, zero): (usize, usize), floor: &Floor) -> Vec<usize> {
    let least = powers.iter().copied().fold(0.0, f32::max) * WITHIN;
    let is_top = |bin: usize, power: f32| {
        let near = around(bin, lobe, powers.len());
        let first = near.start;
        let others = powers.get(near).unwrap_or_default().iter().enumerate();
        // of equal ones the first
        others
            .map(|(i, other)| (first + i, *other))
            .all(|(i, other)| i == bin || other < power || (other == power && i > bin))
    };
    let stands_out = |(bin, power): &(usize, f32)| {
        *power > least && bin.abs_diff(zero) > lobe && f64::from(*power) > floor.at(*bin) * ABOVE_FLOOR && is_top(*bin, *power)
    };
    let mut tops: Vec<(usize, f32)> = powers.iter().copied().enumerate().filter(stands_out).collect();
    tops.sort_by(|a, b| b.1.total_cmp(&a.1));
    tops.truncate(CANDIDATES_MAX);
    let is_apart = |(bin, power): &(usize, f32)| {
        let (before, after) = powers.split_at(*bin);
        drops(before.iter().rev(), *power) && drops(after.iter().skip(1), *power)
    };
    tops.into_iter().filter(is_apart).map(|(bin, _)| bin).collect()
}

/// Whether `powers`, going away from a peak of `power`, fall well below it before one is higher. The end of the spectrum
/// is as good as a valley.
fn drops<'a>(powers: impl Iterator<Item = &'a f32>, power: f32) -> bool {
    for other in powers {
        if *other > power {
            return false;
        }
        if *other * ABOVE_VALLEY < power {
            return true;
        }
    }
    true
}

/// Says of each of `tones`, the strongest first, what it is to the one at `asked`, else to the strongest; the place of
/// that one, if there is a tone. A harmonic past half the sample rate is looked for where it folds back to.
fn name(tones: &mut [Tone], (spectrum, lobe): (&Spectrum, usize), asked: Option<Frequency>) -> Option<usize> {
    let off = |tone: &Tone, from: Frequency| (tone.frequency.get() - from.get()).abs();
    let followed = asked.and_then(|asked| {
        let near = tones.iter().enumerate().min_by(|a, b| off(a.1, asked).total_cmp(&off(b.1, asked)))?;
        let within = (asked.get().abs() * FOLLOWED_WITHIN).max(spectrum.bin_width() * lobe as f64);
        (off(near.1, asked) <= within).then_some(near.0)
    });
    let first = followed.unwrap_or(0);
    let of = tones.get(first)?.frequency.get();
    if let Some(tone) = tones.get_mut(first) {
        tone.is = ToneIs::Fundamental;
    }
    for times in 2..=HARMONIC_MAX {
        let at = folded(of * f64::from(times), spectrum);
        // the frequency is as sure as a part of a bin, its multiples as many times less
        let within = spectrum.bin_width() * (0.5 + 0.1 * f64::from(times));
        let found = tones
            .iter_mut()
            .find(|tone| tone.is == ToneIs::Other && (tone.frequency.get() - at).abs() <= within);
        if let Some(tone) = found {
            tone.is = ToneIs::Harmonic(times);
        }
    }
    Some(first)
}

/// Where sampling puts a tone of `hertz` in `spectrum`.
fn folded(hertz: f64, spectrum: &Spectrum) -> f64 {
    let rate = spectrum.hertz();
    let within = hertz - rate * libm::floor(hertz / rate + 0.5);
    if spectrum.complex { within } else { within.abs() }
}

/// The figures of the tone `first` of `tones` in `powers`.
fn figures((spectrum, powers): (&Spectrum, &[f32]), (tones, first): (&[Tone], usize), lobe: usize) -> Figures {
    let fundamental = tones.get(first).map_or(0.0, |tone| tone.power.get());
    let harmonics: f64 = tones
        .iter()
        .filter(|tone| matches!(tone.is, ToneIs::Harmonic(_)))
        .map(|tone| tone.power.get())
        .sum();
    let zero = sum(powers, around(spectrum.zero_bin(), lobe, powers.len()));
    let rest = (sum(powers, 0..powers.len()) - zero - fundamental).max(0.0);
    let noise = (rest - harmonics).max(0.0);
    let next = tones
        .iter()
        .enumerate()
        .filter(|(nth, _)| *nth != first)
        .map(|(_, tone)| tone.power.get())
        .reduce(f64::max);
    let ratio = |a: f64, b: f64| Fixed::of(a / b);
    Figures {
        distortion: (harmonics > 0.0).then(|| ratio(harmonics, fundamental)),
        distortion_and_noise: ratio(rest, fundamental),
        signal_to_noise: ratio(fundamental, noise),
        spurious_free: next.map(|next| ratio(fundamental, next)),
        noise: Fixed::of(noise),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_time::{Tick, TickSpan};
    use exact_units::Ratio64;
    use ww_si::Count;

    /// Samples a second of the spectra here: a bin is 10 Hz.
    const RATE: u64 = 40_960;
    const FFT: u32 = 4096;
    const NOISE: f32 = 1e-12;

    /// A spectrum of noise with a tone of each power at each bin, spread as a Hann window spreads one on a bin.
    fn spectrum(tones: &[(usize, f32)]) -> (Spectrum, Vec<f32>) {
        // some noise is a little above, some below
        let mut powers: Vec<f32> = (0..=FFT as usize / 2).map(|bin| NOISE * (1.0 + 0.5 * ((bin * 7) % 5) as f32)).collect();
        for (bin, power) in tones {
            powers[*bin] += power * 2.0 / 3.0;
            powers[bin - 1] += power / 6.0;
            powers[bin + 1] += power / 6.0;
        }
        let spectrum = Spectrum {
            rate: Ratio64::int(RATE).expect("a rate"),
            complex: false,
            fft: Count::new(FFT),
            frames: Count::new(1),
            samples: Count::new(u64::from(FFT)),
            held: Count::new(u64::from(FFT)),
            span: TickSpan::new(Tick(0), Tick(1)).expect("in order"),
            channels: Vec::new(),
            highest: Vec::new(),
        };
        (spectrum, powers)
    }

    fn found(tones: &[(usize, f32)], fundamental: Option<Frequency>) -> Tones {
        let (spectrum, powers) = spectrum(tones);
        Tones::of(&spectrum, &powers, (SpectrumSettings::default(), fundamental))
    }

    fn named(tones: &Tones) -> Vec<(f64, ToneIs)> {
        tones.tones.iter().map(|tone| (tone.frequency.get().round(), tone.is)).collect()
    }

    #[test]
    fn harmonics_are_named_and_one_past_half_the_rate_where_it_folds_back() {
        // the fifth harmonic of 5 kHz, 25 kHz, folds back to 15.96 kHz
        let tones = found(&[(500, 0.5), (1000, 5e-5), (1500, 5e-7), (1596, 5e-8), (70, 1e-6)], None);
        let expected = [
            (700.0, ToneIs::Other),
            (5_000.0, ToneIs::Fundamental),
            (10_000.0, ToneIs::Harmonic(2)),
            (15_000.0, ToneIs::Harmonic(3)),
            (15_960.0, ToneIs::Harmonic(5)),
        ];
        assert_eq!(named(&tones), expected);
        let fundamental = tones.fundamental().expect("a tone").power.get();
        assert!((fundamental - 0.5).abs() < 1e-6, "all of its lobe: {fundamental}");
    }

    #[test]
    fn a_chosen_fundamental_is_followed_and_another_gives_way_to_the_strongest() {
        let bins = [(100, 1e-4), (200, 0.5), (300, 1e-5)];
        let of = |hertz| found(&bins, Some(Fixed::of(hertz)));
        let expected = [
            (1_000.0, ToneIs::Fundamental),
            (2_000.0, ToneIs::Harmonic(2)),
            (3_000.0, ToneIs::Harmonic(3)),
        ];
        assert_eq!(named(&of(1_015.0)), expected, "a little off");
        assert_eq!(named(&of(7_000.0))[1], (2_000.0, ToneIs::Fundamental), "no tone is there");
    }

    #[test]
    fn the_figures_are_ratios_of_the_powers_put_in() {
        let tones = found(&[(500, 0.5), (1000, 5e-5), (77, 5e-6)], None);
        let figures = tones.figures.expect("a tone");
        let near = |a: Power, b: f64| assert!((a.get() / b - 1.0).abs() < 1e-3, "{} is not {b}", a.get());
        near(figures.distortion.expect("a harmonic"), 1e-4);
        near(figures.distortion_and_noise, 1.1e-4);
        near(figures.signal_to_noise, 1e5);
        near(figures.spurious_free.expect("another tone"), 1e4);
    }

    #[test]
    fn the_rounding_of_a_strong_tone_is_no_tone() {
        let (spectrum, mut powers) = spectrum(&[(500, 0.5)]);
        powers.iter_mut().filter(|power| **power < 1e-6).for_each(|power| *power = 1e-20);
        powers[900] = 1e-16;
        let tones = Tones::of(&spectrum, &powers, (SpectrumSettings::default(), None));
        assert_eq!(named(&tones), [(5_000.0, ToneIs::Fundamental)]);
    }

    #[test]
    fn noise_and_silence_have_no_tone() {
        assert!(found(&[], None).tones.is_empty());
        let (spectrum, powers) = spectrum(&[]);
        let silent = Tones::of(&spectrum, &vec![0.0; powers.len()], (SpectrumSettings::default(), None));
        assert!(silent.tones.is_empty() && silent.figures.is_none());
        assert_eq!(silent.floor.len(), FLOOR_PARTS_MAX);
    }
}
