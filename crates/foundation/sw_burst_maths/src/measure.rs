//! One burst measured.

use crate::decay::{Decay, NoDecay, Terms, decay};
use crate::level::{Level, rms};
use crate::ring::ring;
use alloc::vec::Vec;

/// Equal parts of a burst its shape is told in.
pub const SHAPE_PARTS: usize = 8;
/// A peak below this many times the noise is none.
const PEAK_MIN: f64 = 3.0;
/// A peak below this share of the level is the rounding of a sum.
const ROUNDING: f64 = 1e-12;

/// What a burst is, its times in samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    /// The level of the quiet signal before it; 0 where that is not known.
    pub level: f64,
    /// The RMS of the noise on it.
    pub noise: f64,
    /// The largest distance from the level.
    pub peak: f64,
    /// From the first sample to the peak.
    pub rise: f64,
    /// The sum of the squared distances from the level: times the length of a sample, its energy.
    pub squares: f64,
    /// How fast it rings, in periods a sample; None where it does not.
    pub ring: Option<f64>,
    /// How it decays after the peak, or why it does not.
    pub decay: Result<Decay, NoDecay>,
    /// The RMS in equal parts of it, the highest 1; None where there are fewer samples than parts or all are 0.
    pub shape: Option<[f64; SHAPE_PARTS]>,
}

/// Measures the burst of the even samples `burst`, with the quiet ones before it, as many as there are.
///
/// None without a sample, or where one is no finite number.
pub fn measure(quiet: &[f64], burst: &[f64], terms: Terms) -> Option<Measured> {
    if burst.is_empty() || quiet.iter().chain(burst).any(|v| !v.is_finite()) {
        return None;
    }
    let Level { mean, noise } = Level::of(quiet);
    let values: Vec<f64> = burst.iter().map(|v| v - mean).collect();
    let (at, peak) = top(&values);
    let squares = values.iter().map(|v| v * v).sum();
    let after = values.get(at..).unwrap_or_default();
    let is_silent = peak <= PEAK_MIN * noise || peak <= ROUNDING * mean.abs();
    let ring = if is_silent { None } else { ring(after, noise) };
    Some(Measured {
        level: mean,
        noise,
        peak,
        rise: at as f64,
        squares,
        ring,
        decay: if is_silent {
            Err(NoDecay::Silent)
        } else {
            decay(after, (ring, noise), terms)
        },
        shape: shape(&values),
    })
}

/// The place and the size of the largest of `values`, the first of equal ones.
fn top(values: &[f64]) -> (usize, f64) {
    let mut top = (0, 0.0);
    for (at, value) in values.iter().enumerate() {
        if value.abs() > top.1 {
            top = (at, value.abs());
        }
    }
    top
}

fn shape(values: &[f64]) -> Option<[f64; SHAPE_PARTS]> {
    if values.len() < SHAPE_PARTS {
        return None;
    }
    let edge = |at: usize| values.len() * at / SHAPE_PARTS;
    let part = |at: usize| values.get(edge(at)..edge(at + 1)).unwrap_or_default();
    let heights: [f64; SHAPE_PARTS] = core::array::from_fn(|at| rms(part(at).iter().copied()));
    let most = heights.iter().copied().fold(0.0_f64, f64::max);
    (most > 0.0).then(|| heights.map(|height| height / most))
}
