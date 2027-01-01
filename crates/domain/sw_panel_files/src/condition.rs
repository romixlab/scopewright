//! Whether a part of a panel is off: its `off-when` lines, each a comparison of a value with a constant.

use crate::fit::{constant, constant_text};
use crate::number::{self, Measure};
use ww_panel::{ComparisonOwned, Number, PanelOwned, ValueOwned as Constant};
use ww_self::{ApiBundleOwned, TypeOwned, ValueOwned};

/// The item has a value that no comparison fits.
const NO_NUMBER: &str = "The value is no number, and the panel compares it with one";

/// This version cannot tell, so the part stays off.
const UNKNOWN_TEST: &str = "This version does not know this comparison";

/// Whether `test` of `panel` holds for `value`, of type `ty`, of an item of a device.
///
/// # Errors
///
/// Why it cannot be told, in words: the constant is of another type or unit than the item.
pub fn holds(
    panel: &PanelOwned,
    test: &ComparisonOwned,
    value: &ValueOwned,
    (ty, model): (&TypeOwned, &ApiBundleOwned),
) -> Result<bool, String> {
    let than = |limit: &Number| {
        let measure = Measure::of(ty, model).ok_or(NO_NUMBER)?;
        let limit = measure.constant(panel, limit)?;
        // a value that is none is neither above nor below
        Ok::<_, String>(number::number(value, ty, model).map(|number| (number, limit)))
    };
    match test {
        ComparisonOwned::Is(given) => is(panel, given, value, (ty, model)),
        ComparisonOwned::IsNot(given) => is(panel, given, value, (ty, model)).map(|is| !is),
        ComparisonOwned::Above(limit) => Ok(than(limit)?.is_some_and(|(number, limit)| number > limit)),
        ComparisonOwned::Below(limit) => Ok(than(limit)?.is_some_and(|(number, limit)| number < limit)),
        ComparisonOwned::Unknown(_) => Err(UNKNOWN_TEST.to_owned()),
    }
}

fn is(
    panel: &PanelOwned,
    given: &Constant,
    value: &ValueOwned,
    (ty, model): (&TypeOwned, &ApiBundleOwned),
) -> Result<bool, String> {
    if let (Constant::Number(limit), Some(measure)) = (given, Measure::of(ty, model)) {
        let limit = measure.constant(panel, limit)?;
        // as far apart as a step of the smallest number a device stores is from a rounding of f64
        let is_near = |number: f64| (number - limit).abs() <= limit.abs().max(1e-12) * 1e-9;
        return Ok(number::number(value, ty, model).is_some_and(is_near));
    }
    Ok(constant(panel, given, ty, model)? == *value)
}

/// Whether `test` of `panel` holds for the setting whose value is `value`, as a field shows it.
///
/// # Errors
///
/// As [holds].
pub fn holds_for_setting(panel: &PanelOwned, test: &ComparisonOwned, value: &str) -> Result<bool, String> {
    let same = |given: &Constant| match given {
        Constant::Bool(on) => value == if *on { "true" } else { "false" },
        given => value == constant_text(panel, given),
    };
    let than = |limit: &Number| {
        let number = value.parse::<f64>().map_err(|error| format!("{NO_NUMBER}: {error}"))?;
        Ok::<_, String>((number, limit.to_f64()))
    };
    match test {
        ComparisonOwned::Is(given) => Ok(same(given)),
        ComparisonOwned::IsNot(given) => Ok(!same(given)),
        ComparisonOwned::Above(limit) => than(limit).map(|(number, limit)| number > limit),
        ComparisonOwned::Below(limit) => than(limit).map(|(number, limit)| number < limit),
        ComparisonOwned::Unknown(_) => Err(UNKNOWN_TEST.to_owned()),
    }
}
