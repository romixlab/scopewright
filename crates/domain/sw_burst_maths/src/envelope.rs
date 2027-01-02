//! The envelope of a burst after its peak: its RMS in blocks.

use crate::level::rms;
use alloc::vec::Vec;
use exact_units::Count;
use exact_units::units::Sample;

/// Blocks of a pulse without a ring.
const PULSE_BLOCKS: f64 = 64.0;
/// The most blocks of a ring: more half periods share one.
const RING_BLOCKS_MAX: f64 = 200.0;
/// The fewest samples in a block of a ring: fewer do not see a half period whole.
const RING_SAMPLES_MIN: Count<Sample, u8> = Count::new(4);

/// The height of a signal over blocks of equal length.
pub(crate) struct Envelope {
    /// The middle of each block, the whole length 1.
    pub(crate) times: Vec<f64>,
    pub(crate) heights: Vec<f64>,
    /// What the noise alone gives.
    pub(crate) noise: f64,
    /// Samples the blocks cover.
    pub(crate) long: f64,
}

impl Envelope {
    /// The envelope of `after`, which rings with `ring` periods a sample; the height of a ring is its amplitude.
    pub(crate) fn of(after: &[f64], ring: Option<f64>, noise: f64) -> Self {
        let long = after.len() as f64;
        let (block, gain) = match ring {
            Some(ring) => {
                let half = 0.5 / ring;
                let halves = libm::ceil(long / half / RING_BLOCKS_MAX).max(libm::ceil(f64::from(RING_SAMPLES_MIN.get()) / half));
                (half * halves.max(1.0), core::f64::consts::SQRT_2)
            }
            None => ((long / PULSE_BLOCKS).max(1.0), 1.0),
        };
        let blocks = libm::floor(long / block + 1e-9) as usize;
        let edge = |at: usize| libm::round(at as f64 * block) as usize;
        let of_block = |at: usize| after.get(edge(at)..edge(at + 1).min(after.len())).unwrap_or_default();
        Self {
            times: (0..blocks).map(|at| (at as f64 + 0.5) / blocks as f64).collect(),
            heights: (0..blocks).map(|at| gain * rms(of_block(at).iter().copied())).collect(),
            noise: gain * noise,
            long: blocks as f64 * block,
        }
    }

    /// The length of a block, the whole length 1.
    pub(crate) fn block(&self) -> f64 {
        1.0 / self.heights.len().max(1) as f64
    }

    /// The blocks from the one at `from` on.
    pub(crate) fn tail(&self, from: usize) -> Self {
        let rest = |values: &[f64]| values.iter().skip(from).copied().collect();
        Self {
            times: rest(&self.times),
            heights: rest(&self.heights),
            noise: self.noise,
            long: self.long,
        }
    }

    /// The sum of the squared distances of the heights from their mean.
    pub(crate) fn spread(&self) -> f64 {
        let mean = self.heights.iter().sum::<f64>() / self.heights.len().max(1) as f64;
        self.heights.iter().map(|height| (height - mean) * (height - mean)).sum()
    }
}
