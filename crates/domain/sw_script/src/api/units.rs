//! Numbers without a unit: which types take one, and what a script is told where a quantity needs its unit.

use super::convert::{Place, TOLD_MAX, bare, is_time};
use crate::decimal::{Decimal, NANO};
use crate::value::{DEPTH_MAX, Value};
use serde_json::Value as Json;
use sw_api_types::{SessionSpan, SessionTime};
use ww_json::Step;
use ww_quantity::{DynPrefix, DynQuantity, DynUnit, coded_of, count_of, fixed_of, unit_of};
use ww_self::{ApiBundleOwned, TypeOwned};

/// The units of an angle and of a level: bases of their own as those of counts are, but they measure.
const MEASURES: [&str; 3] = ["Radian", "Neper", "NeperLoss"];

/// `value` as the strict codec reads it at `place`: a number for a count or an index has its unit there, since that codec
/// wants one of each. Where the type is not known, and below `depth` levels, it stays as it is.
pub(super) fn sent<'m>(model: &'m ApiBundleOwned, value: &Value, place: Option<Place<'m>>, depth: usize) -> Json {
    let (Some(place), Some(below)) = (place, depth.checked_sub(1)) else {
        return value.to_json();
    };
    let inner = |value: &Value, step: &Step| sent(model, value, place.inner(step, model, DEPTH_MAX), below);
    match value {
        Value::Map(fields) => {
            let fields = fields.iter().map(|(name, value)| (name.clone(), inner(value, &Step::Field(name.clone()))));
            Json::Object(fields.collect())
        }
        Value::List(values) => values.iter().enumerate().map(|(index, value)| inner(value, &Step::Index(index))).collect(),
        Value::Quantity(length) if place.ty().and_then(|ty| bare(ty, model)).is_some_and(|ty| is_time(ty, model)) => {
            time_after(length).map_or_else(|| value.to_json(), |at| Value::Time(at).to_json())
        }
        value => match plain_number(value).zip(place.ty().and_then(|ty| count_symbol(model, ty))) {
            Some((number, symbol)) => Json::from(format!("{number} {symbol}")),
            None => value.to_json(),
        },
    }
}

/// The time `length` after the session's start, as `5 ms`; `None` for one in another unit than seconds, and for a part of
/// a nanosecond.
fn time_after(length: &DynQuantity) -> Option<SessionTime> {
    let nanos = (length.unit.symbol() == "s").then(|| Decimal::of(length)?.at(NANO)).flatten()?;
    Some(SessionTime::new(SessionSpan::new(i64::try_from(nanos).ok()?)))
}

/// `value` as text when it is a number without a unit; one of many digits is a text in a script.
pub(super) fn plain_number(value: &Value) -> Option<String> {
    match value {
        Value::Integer(number) => Some(number.to_string()),
        Value::Float(number) => number.is_finite().then(|| number.to_string()),
        Value::Text(text) => {
            let text = text.trim();
            let is_number = text.len() <= TOLD_MAX && text.parse::<f64>().is_ok_and(f64::is_finite);
            is_number.then(|| text.to_owned())
        }
        _ => None,
    }
}

/// The symbol of what `ty` counts; `None` for a type that is no count and no index, and for one that names no unit.
pub(super) fn count_symbol(model: &ApiBundleOwned, ty: &TypeOwned) -> Option<String> {
    let ty = bare(ty, model)?;
    if let Some(of) = count_of(ty, model) {
        return of.named_symbol();
    }
    let whole = |unit: &DynUnit| is_counted(unit).then(|| unit.symbol());
    match fixed_of(ty, model) {
        // with a prefix it measures: a plain 5 for a type in KiB may mean 5 bytes
        Some(fixed) => (fixed.prefix == DynPrefix::UNIT).then(|| whole(&fixed.unit)).flatten(),
        None => whole(&unit_of(ty, model)?),
    }
}

/// Whether `unit` counts things, as items, samples and bytes do: one base of its own, and nothing that is measured.
fn is_counted(unit: &DynUnit) -> bool {
    let Some(dim) = unit.dim() else { return false };
    let [counted] = dim.bases() else { return false };
    dim.exps().iter().all(|exp| exp.is_zero()) && counted.exp.whole() == Some(1) && !MEASURES.contains(&counted.base.name.as_str())
}

/// The unit a quantity of type `ty` is in, and that unit as such a value is written, with the type's prefix.
pub(super) fn unit_and_symbol(model: &ApiBundleOwned, ty: &TypeOwned) -> Option<(DynUnit, String)> {
    if let Some(unit) = unit_of(ty, model) {
        let symbol = unit.symbol();
        return Some((unit, symbol));
    }
    let fixed = fixed_of(ty, model).or_else(|| coded_of(ty, model).map(|coded| coded.linear))?;
    // a scale without a prefix of its own is told as a factor, which nobody writes
    let symbol = Some(fixed.symbol())
        .filter(|symbol| !symbol.starts_with('·'))
        .unwrap_or_else(|| fixed.unit.symbol());
    Some((fixed.unit, symbol))
}

/// How to write `value`, a number without a unit, for a quantity of type `ty`; `None` for any other.
pub(super) fn with_unit(model: &ApiBundleOwned, value: &Value, ty: &TypeOwned) -> Option<String> {
    let number = plain_number(value)?;
    let ty = bare(ty, model)?;
    let symbol = if is_time(ty, model) {
        "s".to_owned()
    } else {
        unit_and_symbol(model, ty)?.1
    };
    Some(format!(": write its unit, `q(\"{number} {symbol}\")`"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_takes_a_number_and_a_measure_does_not() {
        let unit = |name: &str| DynUnit::from_name(name).expect(name);
        for name in ["Item", "Sample", "Byte", "Bit", "Channel"] {
            assert!(is_counted(&unit(name)), "{name} counts");
        }
        for name in ["Volt", "Second", "Hertz", "Baud", "Radian", "Degree", "Decibel", "Ratio"] {
            assert!(!is_counted(&unit(name)), "{name} measures");
        }
    }
}
