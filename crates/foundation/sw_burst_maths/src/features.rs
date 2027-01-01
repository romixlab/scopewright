//! The features of bursts put on one scale, so that a length and a frequency can be compared.

use alloc::vec;
use alloc::vec::Vec;

/// The least spread of a size, in decades: bursts that differ by less than about 1 % are alike in it.
const SIZE_SPREAD_MIN: f64 = 0.004;
/// The least spread of the parts of a shape, whose highest is 1.
const PART_SPREAD_MIN: f64 = 0.02;

/// The spread left in the two halves of a single normal bunch, as a share of its own: the root of 1 - 2/pi.
const HALVED: f64 = 0.603;

/// How the values of a feature are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compared {
    /// A size above 0, by its ratio: a length, a peak, an energy, a time, a frequency.
    Size,
    /// A part of a shape, by its difference. All parts share one scale and count as one feature together.
    Part,
}

/// A feature of every burst.
#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    /// How its values are compared.
    pub compared: Compared,
    /// The value of each burst in order; no finite number where a burst does not have it.
    pub values: Vec<f64>,
}

/// The bursts as points, one axis a feature.
pub(crate) struct Points {
    /// The place of each burst that has every feature, and its point.
    pub(crate) points: Vec<(usize, Vec<f64>)>,
    /// What each axis counts in a distance.
    pub(crate) weights: Vec<f64>,
}

/// The mean of `values` and their spread about it, the root of the mean square over one less than their number.
pub(crate) fn mean_and_spread(values: impl Iterator<Item = f64> + Clone) -> (f64, f64) {
    let (many, sum) = values.clone().fold((0.0, 0.0), |(many, sum), v| (many + 1.0, sum + v));
    let mean = sum / f64::max(many, 1.0);
    let squares: f64 = values.map(|v| (v - mean) * (v - mean)).sum();
    (mean, libm::sqrt(squares / f64::max(many - 1.0, 1.0)))
}

/// The spread of `values` that tells kinds apart: smaller than `spread` where they fall into two bunches of `least` at
/// least, so that a feature with two kinds in it counts more than one of chance alone.
fn telling(mut values: Vec<f64>, spread: f64, least: usize) -> f64 {
    values.sort_by(f64::total_cmp);
    let many = values.len();
    // the sums of the values and of their squares up to each, and what is left inside the two parts cut there
    let all = values.iter().fold((0.0, 0.0), |(sum, squares), v| (sum + v, squares + v * v));
    let inside = |(sum, squares): (f64, f64), many: usize| squares - sum * sum / many as f64;
    let (mut below, mut best) = ((0.0, 0.0), f64::INFINITY);
    for (value, taken) in values.iter().zip(1_usize..) {
        below = (below.0 + value, below.1 + value * value);
        let rest = many - taken;
        if taken >= least && rest >= least {
            best = best.min(inside(below, taken) + inside((all.0 - below.0, all.1 - below.1), rest));
        }
    }
    spread.min(libm::sqrt(best.max(0.0) / many.max(1) as f64) / HALVED)
}

impl Points {
    /// The points of `bursts` bursts; `least` gives the fewest of a group from the number that can be compared.
    pub(crate) fn of(features: &[Feature], bursts: usize, least: impl Fn(usize) -> usize) -> Self {
        let raw = |burst: usize| -> Option<Vec<f64>> { features.iter().map(|feature| feature.at(burst)).collect() };
        let mut points: Vec<(usize, Vec<f64>)> = (0..bursts).filter_map(|burst| Some((burst, raw(burst)?))).collect();
        let least = least(points.len());
        let axes: Vec<(f64, f64)> = (0..features.len())
            .map(|axis| mean_and_spread(points.iter().filter_map(move |(_, point)| point.get(axis).copied())))
            .collect();
        let parts = features.iter().filter(|feature| feature.compared == Compared::Part).count().max(1) as f64;
        let of_parts = || features.iter().zip(&axes).filter(|(feature, _)| feature.compared == Compared::Part);
        let shared = libm::sqrt(of_parts().map(|(_, (_, spread))| spread * spread).sum::<f64>() / parts);
        let mut weights = vec![1.0; features.len()];
        for ((feature, (mean, spread)), (axis, weight)) in features.iter().zip(axes).zip(weights.iter_mut().enumerate()) {
            let unit = match feature.compared {
                Compared::Size => {
                    let values = points.iter().filter_map(|(_, point)| point.get(axis)).map(|v| v - mean).collect();
                    telling(values, spread, least).max(SIZE_SPREAD_MIN)
                }
                Compared::Part => {
                    *weight = 1.0 / parts;
                    shared.max(PART_SPREAD_MIN)
                }
            };
            for number in points.iter_mut().filter_map(|(_, point)| point.get_mut(axis)) {
                *number = (*number - mean) / unit;
            }
        }
        Self { points, weights }
    }
}

impl Feature {
    /// The value of a burst on the scale it is compared on; None where it has none.
    fn at(&self, burst: usize) -> Option<f64> {
        let value = self.values.get(burst).copied().filter(|v| v.is_finite())?;
        match self.compared {
            Compared::Size => (value > 0.0).then(|| libm::log10(value)),
            Compared::Part => Some(value),
        }
    }
}
