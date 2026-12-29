//! The numbers of one band over those of another, with their errors.

use super::sample::BandFound;
use sw_items::recipe::RecipeMeasure;

/// Why the ratio of two bands of one step has no error.
pub(super) const ONE_FIT: &str = "Ratios of two bands that one step found have no error here: fitted together, their errors depend on each \
                       other. The step's own ratios have the right one.";
/// Why the ratio of two bands of different steps has no error.
const NO_OWN_ERROR: &str = "A ratio has no error where one of its two bands has none.";

/// `number` times `factor`.
pub(super) fn times(number: RecipeMeasure, factor: f64) -> RecipeMeasure {
    RecipeMeasure {
        value: number.value * factor,
        error: number.error.map(|error| (error * factor).abs()),
    }
}

/// Whether one step found both bands. It may have fitted them together, and no step tells how their errors go together.
pub(super) fn is_of_one_step(a: &BandFound, b: &BandFound) -> bool {
    a.at.step == b.at.step
}

/// `number` without its error.
const fn bare(number: RecipeMeasure) -> RecipeMeasure {
    RecipeMeasure { value: number.value, error: None }
}

/// The ratio of two numbers of the bands `a` and `b`: without an error where [one step](is_of_one_step) found both.
fn ratio_of(a: &BandFound, b: &BandFound, (of_a, of_b): (RecipeMeasure, RecipeMeasure)) -> Option<RecipeMeasure> {
    let ratio = ratio(of_a, of_b)?;
    Some(if is_of_one_step(a, b) { bare(ratio) } else { ratio })
}

/// `a` over `b` with the errors of both carried over, taken as independent of each other; `None` over 0.
fn ratio(a: RecipeMeasure, b: RecipeMeasure) -> Option<RecipeMeasure> {
    let value = a.value / b.value;
    let error = a.error.zip(b.error).map(|(of_a, of_b)| of_a.hypot(value * of_b) / b.value.abs());
    value.is_finite().then_some(RecipeMeasure { value, error })
}

pub(super) fn ratio_of_heights(a: &BandFound, b: &BandFound) -> Option<RecipeMeasure> {
    let up = a.units.up.factor_to(&b.units.up)?;
    ratio_of(a, b, (times(a.band.height, up), b.band.height))
}

pub(super) fn ratio_of_areas(a: &BandFound, b: &BandFound) -> Option<RecipeMeasure> {
    let both = a.units.up.factor_to(&b.units.up)? * a.units.across.factor_to(&b.units.across)?;
    ratio_of(a, b, (times(a.band.area, both), b.band.area))
}

/// Why a ratio of the bands `a` and `b` has no error; `None` where each has one, or where there is no ratio.
pub(super) fn why_no_error(a: &BandFound, b: &BandFound) -> Option<&'static str> {
    let ratios = [ratio_of_heights(a, b), ratio_of_areas(a, b)];
    let is_bare = ratios.iter().flatten().any(|ratio| ratio.error.is_none());
    is_bare.then_some(if is_of_one_step(a, b) { ONE_FIT } else { NO_OWN_ERROR })
}
