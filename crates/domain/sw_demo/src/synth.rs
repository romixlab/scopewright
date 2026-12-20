//! Scene 3's sound: noise whose spectrogram draws the wordmark, made by an inverse short-time Fourier transform.
//!
//! The image of the wordmark has one column per time step of the spectrogram the app computes by default (FFT of
//! 4096 points, Hann window, 75 % overlap) and one row per frequency bin between 2 and 18 kHz. Each frame's spectrum
//! takes its magnitudes from a column, each bin a random phase from a fixed seed; the frames' inverse transforms,
//! Hann windowed, add up to the sound. Frames are made as the sound is asked for, so no step makes them all.

use crate::wordmark;
use core::num::NonZeroU32;
use eventfull_dsp::{Complex, Fft, Window};
use ww_si::Count;
use ww_si::units::{Frame, Sample};

/// Samples a second of the sound.
pub const RATE: NonZeroU32 = NonZeroU32::new(48_000).expect("above 0");

/// Points of each frame's transform, and of the spectrogram's FFT that shows the word.
pub const FFT: u32 = 4096;

/// Samples from one frame to the next: a quarter of the frame, so frames overlap by 75 %.
pub const HOP: u32 = FFT / 4;

/// Samples of the whole sound: 6 s.
pub const SOUND_SAMPLES: Count<Sample, u64> = Count::new(6 * RATE.get() as u64);

/// Frames of the sound, each a time step of the spectrogram: as many as fit in it whole.
const FRAMES: Count<Frame, u32> = Count::new(((SOUND_SAMPLES.get() - FFT as u64) / HOP as u64) as u32 + 1);

/// Frames before and after the word, about 0.3 s each, where the sound is the floor alone.
const MARGIN_FRAMES: Count<Frame, u32> = Count::new(14);

/// Frames that draw the word, one column of its image each: those between the margins.
const WORD_FRAMES: Count<Frame, u32> = Count::new(FRAMES.get() - 2 * MARGIN_FRAMES.get());

/// The lowest frequency the word reaches, as the bin of the FFT nearest it.
const LOW_BIN: u32 = bin_of(2_000);

/// The bin over the highest frequency the word reaches.
const HIGH_BIN: u32 = bin_of(18_000);

/// The amplitude of a bin the word covers whole, before the window: about 0.8 at the sound's loudest.
const INK: f32 = 0.006;

/// The amplitude of every bin, under the word and around it: noise 34 dB under the word, as a room has.
const FLOOR: f32 = 0.0002;

/// The seed of the bins' phases: every run makes the same sound.
const SEED: u64 = 0x5c0b_e3a1_7e11_0001;

const _: () = assert!(MARGIN_FRAMES.get() * 2 < FRAMES.get(), "room for the word between the margins");
const _: () = assert!(LOW_BIN < HIGH_BIN && HIGH_BIN < FFT / 2, "the word's bins lie under the Nyquist bin");

/// The bin of an FFT of [FFT] points at [RATE] nearest `hertz`.
const fn bin_of(hertz: u32) -> u32 {
    (hertz * FFT + RATE.get() / 2) / RATE.get()
}

/// The sound being made: the frames added so far, and what the next one needs.
pub(crate) struct Synth {
    fft: Fft,
    window: Vec<f32>,
    /// The wordmark's coverage, [HIGH_BIN] - [LOW_BIN] rows of the word's columns, the highest bin's row first.
    image: Vec<f32>,
    /// The sound with a frame's room after it: the samples before [Self::frames] hops are whole.
    sound: Vec<f32>,
    /// Frames added.
    frames: Count<Frame, u32>,
    /// The phases' generator.
    seed: u64,
    /// The transform's points, kept to spare an allocation each frame.
    spectrum: Vec<Complex>,
}

impl Synth {
    /// The sound before its first frame.
    pub(crate) fn new() -> Self {
        let columns = u16::try_from(WORD_FRAMES.get()).expect("frames of 6 s fit a u16");
        let rows = u16::try_from(HIGH_BIN - LOW_BIN).expect("bins of a 4096 point FFT fit a u16");
        Self {
            fft: Fft::new(FFT as usize),
            window: Window::Hann.coefficients(FFT as usize),
            image: wordmark::coverage(columns, rows),
            sound: vec![0.0; (SOUND_SAMPLES.get() + u64::from(FFT)) as usize],
            frames: Count::new(0),
            seed: SEED,
            spectrum: vec![Complex::default(); FFT as usize],
        }
    }

    /// The sound's samples from `from` up to `to`, the frames they need made first.
    ///
    /// # Panics
    ///
    /// When the samples are none or run past the sound.
    pub(crate) fn part(&mut self, (from, to): (Count<Sample, u64>, Count<Sample, u64>)) -> &[f32] {
        assert!(from.get() < to.get(), "at least one sample");
        assert!(to.get() <= SOUND_SAMPLES.get(), "samples of the sound");
        let frames = to.get().div_ceil(u64::from(HOP)).min(u64::from(FRAMES.get())) as u32;
        while self.frames.get() < frames {
            self.add_frame();
        }
        self.sound.get(from.get() as usize..to.get() as usize).expect("the sound holds its samples")
    }

    /// Adds the next frame: its spectrum from the image's column, random phases, the inverse transform windowed.
    fn add_frame(&mut self) {
        self.spectrum.fill(Complex::default());
        let column = self.frames.get().checked_sub(MARGIN_FRAMES.get()).filter(|c| *c < WORD_FRAMES.get());
        for bin in 1..FFT / 2 {
            let amplitude = FLOOR + column.map_or(0.0, |column| INK * self.ink(column, bin));
            let phase = next_phase(&mut self.seed);
            // Half each way of the bin: the transform of the pair is a cosine of `amplitude`.
            let half = Complex {
                re: amplitude / 2.0 * libm::cosf(phase),
                im: amplitude / 2.0 * libm::sinf(phase),
            };
            if let Some(low) = self.spectrum.get_mut(bin as usize) {
                *low = Complex { re: half.re, im: -half.im };
            }
            if let Some(high) = self.spectrum.get_mut((FFT - bin) as usize) {
                *high = half;
            }
        }
        // The forward transform of the conjugate spectrum is the conjugate of the inverse; its real part is the same.
        self.fft.run(&mut self.spectrum);
        let start = (self.frames.get() * HOP) as usize;
        let into = self.sound.iter_mut().skip(start);
        for ((out, point), weight) in into.zip(&self.spectrum).zip(&self.window) {
            *out += point.re * weight;
        }
        self.frames = Count::new(self.frames.get() + 1);
    }

    /// How much of the cell at `column` of the word and frequency bin `bin` the wordmark covers, 0 to 1.
    fn ink(&self, column: u32, bin: u32) -> f32 {
        if !(LOW_BIN..HIGH_BIN).contains(&bin) {
            return 0.0;
        }
        let row = HIGH_BIN - 1 - bin;
        let at = row * WORD_FRAMES.get() + column;
        self.image.get(at as usize).copied().unwrap_or(0.0)
    }
}

/// The next phase of `seed`'s sequence, 0 to 2π: splitmix64.
fn next_phase(seed: &mut u64) -> f32 {
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32 * core::f32::consts::TAU
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The power of bin `bin` in the frame at `frame`, Hann windowed as the spectrogram does.
    fn power(sound: &[f32], frame: u32, bin: u32) -> f32 {
        let fft = Fft::new(FFT as usize);
        let window = Window::Hann.coefficients(FFT as usize);
        let start = (frame * HOP) as usize;
        let mut points: Vec<Complex> = sound[start..start + FFT as usize]
            .iter()
            .zip(&window)
            .map(|(s, w)| Complex { re: s * w, im: 0.0 })
            .collect();
        fft.run(&mut points);
        points[bin as usize].power()
    }

    #[test]
    fn the_spectrum_holds_the_word_where_the_image_has_ink_and_the_floor_elsewhere() {
        let mut synth = Synth::new();
        let sound = synth.part((Count::new(0), SOUND_SAMPLES)).to_vec();
        let column = WORD_FRAMES.get() / 2;
        let frame = MARGIN_FRAMES.get() + column;
        let (inked, bare) = (LOW_BIN..HIGH_BIN).partition::<Vec<u32>, _>(|bin| synth.ink(column, *bin) > 0.99);
        assert!(!inked.is_empty() && !bare.is_empty(), "the column crosses ink and gaps");
        let mean = |bins: &[u32]| bins.iter().map(|bin| power(&sound, frame, *bin)).sum::<f32>() / bins.len() as f32;
        let contrast = mean(&inked) / mean(&bare.iter().copied().filter(|b| synth.ink(column, *b) == 0.0).collect::<Vec<_>>());
        assert!(contrast > 30.0, "ink stands 15 dB over the gaps between it: {contrast}");
        let peak = sound.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        assert!((0.1..1.0).contains(&peak), "the sound is loud and does not clip: {peak}");
    }

    #[test]
    fn samples_asked_for_in_pieces_are_those_of_the_whole_sound() {
        let whole = Synth::new().part((Count::new(0), SOUND_SAMPLES)).to_vec();
        let mut pieces = Synth::new();
        let mut joined = Vec::new();
        for (from, to) in [(0, 800), (800, 50_000), (50_000, SOUND_SAMPLES.get())] {
            joined.extend_from_slice(pieces.part((Count::new(from), Count::new(to))));
        }
        assert!(joined == whole, "the same samples, however they were asked for");
    }
}
