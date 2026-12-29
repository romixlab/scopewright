//! The numbers of one band over those of another, with their errors.

use super::sample::{BandFound, Correlations, Sample};
use sw_items::recipe::RecipeMeasure;

/// Why the ratio of two bands of one step has no error, though both bands have one.
pub(super) const ONE_FIT: &str = "Ratios of two bands that were fitted together have no error where their step does not say how \
                                  the errors of the two depend on each other. A ratio that the step itself gives has the right one.";
/// Why the ratio of two bands has no error where one of them has none.
const NO_OWN_ERROR: &str = "A ratio has no error where one of its two bands has none.";
/// How far two numbers are from each other at most that are the same but for rounding, as a share of them.
const SAME_SHARE_MAX: f64 = 1e-9;

/// `number` times `factor`.
pub(super) fn times(number: RecipeMeasure, factor: f64) -> RecipeMeasure {
    RecipeMeasure {
        value: number.value * factor,
        error: number.error.map(|error| (error * factor).abs()),
    }
}

/// The number of two bands that a ratio is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Of {
    Heights,
    Areas,
}

/// Two bands of one table, to take the ratios of the first over the second.
pub(super) struct Pair<'a> {
    a: &'a BandFound,
    b: &'a BandFound,
    known: Correlations,
}

impl<'a> Pair<'a> {
    /// The bands `a` and `b` of `sample`. Those of two steps are taken as independent of each other.
    pub(super) fn of(sample: &Sample, a: &'a BandFound, b: &'a BandFound) -> Self {
        let mut pair = Self { a, b, known: Correlations::INDEPENDENT };
        if !pair.is_of_two_steps() {
            pair.known = sample.correlations_of(a.at, b.at);
        }
        pair
    }

    /// Whether another step found the one band than the other.
    pub(super) fn is_of_two_steps(&self) -> bool {
        self.a.at.step != self.b.at.step
    }

    /// The number `of` each of the two in one unit, and how their errors correlate; `None` where the units do not go together.
    fn numbers(&self, of: Of) -> Option<([RecipeMeasure; 2], Option<f64>)> {
        let (a, b) = (self.a, self.b);
        let up = a.units.up.factor_to(&b.units.up)?;
        Some(match of {
            Of::Heights => ([times(a.band.height, up), b.band.height], self.known.heights),
            Of::Areas => {
                let across = a.units.across.factor_to(&b.units.across)?;
                ([times(a.band.area, up * across), b.band.area], self.known.areas)
            }
        })
    }

    /// The first over the second; `None` over 0. It has an error where both have one and it is known how those correlate.
    pub(super) fn ratio(&self, of: Of) -> Option<RecipeMeasure> {
        let ([a, b], correlation) = self.numbers(of)?;
        let value = a.value / b.value;
        let errors = a.error.zip(b.error).zip(correlation);
        let error = errors.map(|((of_a, of_b), correlation)| spread(of_a, value * of_b, correlation) / b.value.abs());
        value.is_finite().then_some(RecipeMeasure { value, error })
    }

    /// Why ratios of the two have no error, a sentence for each that has none.
    pub(super) fn why_no_error(&self) -> impl Iterator<Item = &'static str> {
        [Of::Heights, Of::Areas].into_iter().filter_map(move |of| {
            self.ratio(of).filter(|ratio| ratio.error.is_none())?;
            let ([a, b], _) = self.numbers(of)?;
            Some(if a.error.is_some() && b.error.is_some() {
                ONE_FIT
            } else {
                NO_OWN_ERROR
            })
        })
    }
}

/// The error of the difference of two numbers with the errors `a` and `b` that correlate as `correlation`: the square root of
/// `a² + b² - 2·correlation·a·b`. Written as a sum of squares, it never falls below 0 by rounding.
fn spread(a: f64, b: f64, correlation: f64) -> f64 {
    let own = ((1.0 - correlation) * (1.0 + correlation)).sqrt();
    (a - correlation * b).hypot(own * b)
}

/// What the figure `name` of a step is a ratio of, and the names of its two bands: `Area of band 2 over band 1`. `None` where it
/// is no ratio of bands.
pub(super) fn named(name: &str) -> Option<(Of, &str, &str)> {
    let starts = [("Height of ", Of::Heights), ("Area of ", Of::Areas)];
    let (of, bands) = starts.into_iter().find_map(|(start, of)| Some((of, name.strip_prefix(start)?)))?;
    let (a, b) = bands.split_once(" over ")?;
    Some((of, a, b))
}

/// Whether `own` is the number `other` but for rounding, and lacks no error that `other` has.
pub(super) fn says_as_much(own: RecipeMeasure, other: RecipeMeasure) -> bool {
    let is_same = (own.value - other.value).abs() <= SAME_SHARE_MAX * other.value.abs();
    is_same && (own.error.is_some() || other.error.is_none())
}
