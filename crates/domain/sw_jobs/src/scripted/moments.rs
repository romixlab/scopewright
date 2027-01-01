//! How far samples lie from their mean (TL-387), gathered from single samples and from whole summary nodes in any mix.
//!
//! A node gives its sum and the sum of its squares. Parts are merged by their means, not by their squares, so a small
//! ripple on a large level keeps its digits.

use super::samples::float;
use ww_si::Count;
use ww_si::units::Sample;

/// How many roundings of its squares a node's spread may be and still counts as none.
const ROUNDINGS_MAX: f64 = 8.0;

/// The mean of the samples so far, and the sum of the squares of their distances from it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Moments {
    count: Count<Sample, u64>,
    mean: f64,
    apart: f64,
    /// A node without its squares came by: nobody knows the spread any more.
    is_unknown: bool,
}

impl Moments {
    /// Takes one sample.
    pub(super) fn sample(&mut self, value: f64) {
        self.merge(Count::new(1), value, 0.0);
    }

    /// Takes a node of `count` samples with their `sum` and that of their `squares`; `None` where the summary keeps none.
    pub(super) fn node(&mut self, count: Count<Sample, u64>, sum: f64, squares: Option<f64>) {
        let Some(squares) = squares else {
            self.is_unknown = true;
            return;
        };
        if count.get() == 0 {
            return;
        }
        let mean = sum / float(count.get());
        let apart = squares - sum * mean;
        // equal samples leave only what the squares were rounded by; a NaN stays one
        let apart = if apart <= squares * f64::EPSILON * ROUNDINGS_MAX {
            0.0
        } else {
            apart
        };
        self.merge(count, mean, apart);
    }

    fn merge(&mut self, count: Count<Sample, u64>, mean: f64, apart: f64) {
        let (held, more) = (float(self.count.get()), float(count.get()));
        let all = held + more;
        let between = mean - self.mean;
        self.apart += apart + between * between * held * more / all;
        self.mean += between * more / all;
        self.count = Count::new(self.count.get().saturating_add(count.get()));
    }

    /// One standard deviation of the samples; `None` for fewer than two, and where it is not known.
    pub(super) fn deviation(&self) -> Option<f64> {
        if self.is_unknown || self.count.get() < 2 {
            return None;
        }
        let deviation = (self.apart / float(self.count.get() - 1)).sqrt();
        deviation.is_finite().then_some(deviation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(one: Option<f64>, other: f64) -> bool {
        one.is_some_and(|one| (one - other).abs() <= 1e-9 * other.abs().max(1e-3))
    }

    /// The node over `values`.
    fn node(into: &mut Moments, values: &[f64]) {
        let squares = values.iter().map(|value| value * value).sum();
        into.node(Count::new(values.len() as u64), values.iter().sum(), Some(squares));
    }

    #[test]
    fn nodes_and_samples_give_the_deviation_of_all_samples() {
        let values: Vec<f64> = (0..1_000).map(|n| 5.0 + f64::from(n % 7) * 0.01).collect();
        let mean = values.iter().sum::<f64>() / 1_000.0;
        let expected = (values.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / 999.0).sqrt();
        let mut alone = Moments::default();
        values.iter().for_each(|value| alone.sample(*value));
        assert!(near(alone.deviation(), expected), "{alone:?}");
        let mut mixed = Moments::default();
        values[..36].iter().for_each(|value| mixed.sample(*value));
        node(&mut mixed, &values[36..612]);
        node(&mut mixed, &values[612..996]);
        values[996..].iter().for_each(|value| mixed.sample(*value));
        assert!(near(mixed.deviation(), expected), "{mixed:?}, not {expected}");
    }

    #[test]
    fn equal_samples_have_no_spread() {
        let mut equal = Moments::default();
        node(&mut equal, &[0.1; 640]);
        assert_eq!(equal.deviation(), Some(0.0));
    }

    #[test]
    fn what_nobody_knows_is_not_told() {
        let mut one = Moments::default();
        assert_eq!(one.deviation(), None, "no sample");
        one.sample(3.0);
        assert_eq!(one.deviation(), None, "one sample has no spread");
        one.node(Count::new(64), 64.0, None);
        assert_eq!(one.deviation(), None, "a summary without squares");
    }
}
