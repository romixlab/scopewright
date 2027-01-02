//! One burst measured.

use crate::decay::{Decay, NoDecay, Terms, decay};
use crate::inside::inside;
use crate::level::{Level, rms};
use crate::ring::ring;
use alloc::vec::Vec;

/// Equal parts of a burst its shape is told in.
pub const SHAPE_PARTS: usize = 8;
/// A peak below this many times the noise is none.
const PEAK_MIN: f64 = 3.0;
/// Samples this many times the noise under the largest are as high: of a flat top, chance makes one the largest.
const TOP: f64 = 3.0;
/// A peak below this share of the level is the rounding of a sum.
const ROUNDING: f64 = 1e-12;

/// A decay or why there is none.
type Found = Result<Decay, NoDecay>;

/// What a burst is, its times in samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    /// The level of the quiet signal before it, or the one it falls to where that is not known; 0 where neither is.
    pub level: f64,
    /// The RMS of the noise on it.
    pub noise: f64,
    /// The largest distance from the level.
    pub peak: f64,
    /// From the first sample to the peak: the first one that is as high as the largest within the noise.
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
    let level = Level::of(quiet).unwrap_or_else(|| inside(burst));
    let Level { mean, noise, .. } = level;
    let values: Vec<f64> = burst.iter().map(|v| v - mean).collect();
    let (_, peak) = top(&values);
    let at = values.iter().position(|v| v.abs() >= peak - TOP * noise).unwrap_or(0);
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
            with_level(decay(after, (ring, noise), terms), level.error, |values| decay(values, (ring, noise), terms), after)
        },
        shape: shape(&values),
    })
}

/// The place and the size of the largest of `values`, the first of equal ones.
pub(crate) fn top(values: &[f64]) -> (usize, f64) {
    let mut top = (0, 0.0);
    for (at, value) in values.iter().enumerate() {
        if value.abs() > top.1 {
            top = (at, value.abs());
        }
    }
    top
}

/// `found` with the error of the level in those of its times: how far they move when the level does by its error.
fn with_level(found: Found, error: f64, again: impl Fn(&[f64]) -> Found, after: &[f64]) -> Found {
    let mut found = found?;
    if error > 0.0 {
        let moved: Vec<f64> = after.iter().map(|v| v - error).collect();
        if let Ok(other) = again(&moved) {
            found.first.tau_error = libm::hypot(found.first.tau_error, other.first.tau - found.first.tau);
            if let (Some(own), Some(other)) = (&mut found.second, other.second) {
                own.tau_error = libm::hypot(own.tau_error, other.tau - own.tau);
            }
        }
    }
    Ok(found)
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
