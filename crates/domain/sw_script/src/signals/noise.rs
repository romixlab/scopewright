//! Random numbers from a seed, and noise whose loudness at each frequency a script gives.

use super::{BLOCK_MAX, Picture, SignalError, Work, counted, scaled, single, work};
use eventfull_dsp::{Complex, Fft, Window};
use ww_si::Count;
use ww_si::units::Item;

/// Fewest points of a frame of [Noise].
pub const POINTS_MIN: usize = 64;
/// Most points of a frame of [Noise].
pub const POINTS_MAX: usize = 16_384;

/// Bits of a random number a `f64` holds.
const DOUBLE_BITS: u32 = 53;
/// Bits of a random number a `f32` holds.
const SINGLE_BITS: u32 = 24;

/// A sequence of random numbers, the same for the same seed on every machine: splitmix64.
#[derive(Debug, Clone)]
pub struct Random(u64);

impl Random {
    /// The sequence of `seed`.
    #[must_use]
    pub fn new(seed: i64) -> Self {
        Self(seed.cast_unsigned())
    }

    fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// The next number, from 0 up to and not including 1.
    #[expect(clippy::cast_precision_loss, reason = "53 bits, exact in an f64")]
    pub fn number(&mut self) -> f64 {
        (self.bits() >> (u64::BITS - DOUBLE_BITS)) as f64 / (1_u64 << DOUBLE_BITS) as f64
    }

    /// The next `count` numbers.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] for more than [BLOCK_MAX].
    pub fn numbers(&mut self, count: Count<Item, i64>) -> Result<Vec<f64>, SignalError> {
        let count = counted(count.get(), "random numbers of a call", (0, BLOCK_MAX))?;
        Ok((0..count).map(|_| self.number()).collect())
    }

    /// The next angle, 0 to a whole turn, in radians.
    #[expect(clippy::cast_precision_loss, reason = "24 bits, exact in an f32")]
    fn phase(&mut self) -> f32 {
        (self.bits() >> (u64::BITS - SINGLE_BITS)) as f32 / (1_u64 << SINGLE_BITS) as f32 * core::f32::consts::TAU
    }
}

/// Noise that is as loud at each frequency as it is told, block by block: an inverse short-time Fourier transform.
///
/// Each block starts a frame of [Noise::points] samples under a Hann window, which later blocks go on with, so the
/// loudness changes without a click.
pub struct Noise {
    random: Random,
    fft: Fft,
    window: Vec<f32>,
    /// Samples of a block: how far apart the frames start.
    hop: usize,
    /// The sound from the next block on: what the frames so far add there.
    sound: Vec<f32>,
    /// The points of the transform, kept to spare an allocation each block.
    spectrum: Vec<Complex>,
}

impl Noise {
    /// Noise of `seed` in frames of `points` samples that start `hop` apart.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] and [SignalError::NoPowerOfTwo] for other than a power of two of [POINTS_MIN] to
    /// [POINTS_MAX] points, and for a hop of none or more than a frame.
    pub fn new(seed: i64, points: i64, hop: i64) -> Result<Self, SignalError> {
        let points = counted(points, "points of a frame", (POINTS_MIN, POINTS_MAX))?;
        if !points.is_power_of_two() {
            return Err(SignalError::NoPowerOfTwo);
        }
        Ok(Self {
            random: Random::new(seed),
            hop: counted(hop, "samples from a frame to the next", (1, points))?,
            fft: Fft::new(points),
            window: Window::Hann.coefficients(points),
            sound: vec![0.0; points],
            spectrum: vec![Complex::default(); points],
        })
    }

    /// Samples of a frame.
    #[must_use]
    pub fn points(&self) -> usize {
        self.window.len()
    }

    /// The bytes it holds.
    #[must_use]
    pub fn held(&self) -> usize {
        // the window, the sound, the spectrum of two parts, and half as many factors of two parts
        self.points() * size_of::<f32>() * 5
    }

    /// The work of a block.
    ///
    /// # Errors
    ///
    /// None: the points of a frame are bounded.
    pub fn work(&self) -> Result<Work, SignalError> {
        // the transform goes over its points once for each bit of their number; sines and cosines take as long again
        work(self.points() * 2 * self.points().ilog2() as usize)
    }

    /// The next block: `amplitudes` says how loud each frequency is, from 0 Hz up to half the rate, one for each of
    /// half a frame's points; the one of 0 Hz is left out. None at all is silence, in which the frames before end.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] for another number of amplitudes.
    pub fn block(&mut self, amplitudes: &[f64]) -> Result<Vec<f64>, SignalError> {
        let half = self.points() / 2;
        if !amplitudes.is_empty() {
            if amplitudes.len() != half {
                let half = half as u64;
                return Err(SignalError::Outside { what: "amplitudes, or none for silence", min: half, max: half });
            }
            self.add_frame(amplitudes);
        }
        let block = self.sound.iter().take(self.hop).map(|sample| f64::from(*sample)).collect();
        self.sound.drain(..self.hop);
        self.sound.resize(self.window.len(), 0.0);
        Ok(block)
    }

    /// [Self::block] as loud as `column` of `picture`: its lowest row at the frequency `low`, the rows above at those after it,
    /// `loud` where the drawing covers a cell, and `quiet` added to all, also beside the picture.
    ///
    /// # Errors
    ///
    /// [SignalError::Outside] for a column the picture has not, or a `low` from which its rows reach past the frequencies.
    pub fn column(&mut self, (picture, column): (&Picture, i64), low: i64, (loud, quiet): (f64, f64)) -> Result<Vec<f64>, SignalError> {
        let cells = scaled(&picture.cells(column)?, (loud, quiet));
        let half = self.points() / 2;
        let above = half.checked_sub(cells.len()).ok_or(SignalError::Outside {
            what: "rows of a picture, one for each frequency",
            min: 1,
            max: half as u64,
        })?;
        let low = counted(low, "the frequency of the lowest row", (0, above))?;
        let mut amplitudes = vec![quiet; half];
        for (amplitude, cell) in amplitudes.iter_mut().skip(low).zip(cells.iter().rev()) {
            *amplitude = *cell;
        }
        self.block(&amplitudes)
    }

    /// Adds a frame as loud as `amplitudes`, each frequency at a random phase, to the sound.
    fn add_frame(&mut self, amplitudes: &[f64]) {
        let points = self.points();
        self.spectrum.fill(Complex::default());
        for (bin, amplitude) in amplitudes.iter().enumerate().skip(1) {
            let (amplitude, phase) = (single(*amplitude), self.random.phase());
            // half on each side: the transform of the pair is a cosine of `amplitude`
            let (re, im) = (amplitude / 2.0 * libm::cosf(phase), amplitude / 2.0 * libm::sinf(phase));
            self.spectrum[bin] = Complex { re, im: -im };
            self.spectrum[points - bin] = Complex { re, im };
        }
        // the transform of the conjugate spectrum is the conjugate of the inverse, whose real part is the same
        self.fft.run(&mut self.spectrum);
        for ((sample, point), weight) in self.sound.iter_mut().zip(&self.spectrum).zip(&self.window) {
            *sample += point.re * weight;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_gives_the_same_numbers_again_and_another_gives_others() {
        let of = |seed| Random::new(seed).numbers(Count::new(100)).expect("a few");
        assert_eq!(of(7), of(7));
        assert_ne!(of(7), of(8));
        assert!(of(7).iter().all(|number| (0.0..1.0).contains(number)));
        assert!(Random::new(7).numbers(Count::new(100_001)).is_err());
    }

    #[test]
    fn noise_is_loud_where_it_is_told_to_be_and_ends_in_silence() {
        let mut noise = Noise::new(1, 1024, 256).expect("a frame of 1024");
        let mut amplitudes = vec![0.0; 512];
        amplitudes[100] = 0.5;
        let loud: Vec<f64> = (0..8).flat_map(|_| noise.block(&amplitudes).expect("a block")).collect();
        assert!(loud.iter().any(|sample| sample.abs() > 0.1), "a tone");
        for _ in 0..3 {
            noise.block(&[]).expect("the frames end");
        }
        assert!(noise.block(&[]).expect("silence").iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn a_column_is_as_loud_as_its_cells_the_lowest_row_first() {
        // the top row of the only column is covered, the one below is not
        let picture =
            Picture::of_outline(&[vec![0.0, 1.0, 1.0, 1.0, 1.0, 2.0, 0.0, 2.0], vec![0.0, 0.0, 1.0, 0.0]], (1, 2)).expect("a picture");
        let (mut one, mut other) = (Noise::new(5, 64, 16).expect("a frame"), Noise::new(5, 64, 16).expect("a frame"));
        let mut amplitudes = vec![0.25; 32];
        amplitudes[11] = 0.75;
        assert_eq!(one.column((&picture, 0), 10, (0.5, 0.25)), other.block(&amplitudes));
        assert!(one.column((&picture, 0), 31, (0.5, 0.25)).is_err(), "the upper row lies past the last frequency");
        assert!(one.column((&picture, 1), 10, (0.5, 0.25)).is_err());
    }

    #[test]
    fn a_frame_of_another_length_is_refused() {
        assert_eq!(Noise::new(1, 1000, 256).err(), Some(SignalError::NoPowerOfTwo));
        assert!(Noise::new(1, 32_768, 256).is_err());
        assert!(Noise::new(1, 1024, 1025).is_err());
        assert!(Noise::new(1, 1024, 256).expect("a frame").block(&[1.0]).is_err());
    }
}
