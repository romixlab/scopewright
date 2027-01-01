//! What a signal is where it is quiet: its level and its noise.

use alloc::vec::Vec;

/// Parts the quiet samples are cut into, so that the tail of an earlier burst in one of them does not count.
const PARTS: usize = 8;

/// The level and the noise of a quiet signal.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Level {
    pub(crate) mean: f64,
    /// The RMS distance from the mean.
    pub(crate) noise: f64,
}

impl Level {
    /// The level of `quiet`; 0 without noise where there are too few samples to tell.
    pub(crate) fn of(quiet: &[f64]) -> Self {
        let long = quiet.len() / PARTS;
        if long == 0 {
            return Self::default();
        }
        let parts = || quiet.chunks_exact(long);
        let mean = median(parts().map(mean).collect());
        let noise = median(parts().map(|part| rms(part.iter().map(|v| v - mean))).collect());
        Self { mean, noise }
    }
}

fn mean(part: &[f64]) -> f64 {
    part.iter().sum::<f64>() / part.len().max(1) as f64
}

/// The root of the mean square of `values`; 0 of none.
pub(crate) fn rms(values: impl ExactSizeIterator<Item = f64>) -> f64 {
    let many = values.len().max(1) as f64;
    libm::sqrt(values.map(|v| v * v).sum::<f64>() / many)
}

/// The middle one of `values`, the upper of the two middle ones; 0 of none.
fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}
