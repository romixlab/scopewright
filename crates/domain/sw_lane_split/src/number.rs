//! Which types are numbers, in which unit, and the number a value of one is.

use ww_quantity::{DynCount, DynQuantity, coded_of, count_of, fixed_of, is_any_quantity, point_of, unit_of};
use ww_self::{ApiBundleOwned, TypeOwned, ValueOwned};

/// The symbol of the unit of `ty`, empty for a plain number and one whose unit comes with each value; `None` for a type
/// that is no number.
pub(crate) fn unit(ty: &TypeOwned, bundle: &ApiBundleOwned) -> Option<String> {
    if matches!(ty, TypeOwned::NumericAny(_)) || is_any_quantity(ty, bundle) {
        return Some(String::new());
    }
    if let Some((origin, _)) = point_of(ty, bundle) {
        return Some(origin.symbol);
    }
    if let Some(coded) = coded_of(ty, bundle) {
        return Some(coded.linear.unit.symbol());
    }
    if let Some(fixed) = fixed_of(ty, bundle) {
        return Some(fixed.unit.symbol());
    }
    if let Some(unit) = unit_of(ty, bundle) {
        return Some(unit.symbol());
    }
    if let Some(count) = count_of(ty, bundle) {
        return Some(count.named_symbol().unwrap_or_default());
    }
    eventfull_field::is_counter(ty, bundle).then(String::new)
}

/// Whether `ty` is a number whose unit comes with each value.
pub(crate) fn has_unit_in_value(ty: &TypeOwned, bundle: &ApiBundleOwned) -> bool {
    is_any_quantity(ty, bundle)
}

/// The number that `value`, of type `ty` of `bundle`, is in the unit [unit] tells; `None` for a value that is none.
pub(crate) fn number(value: &ValueOwned, ty: &TypeOwned, bundle: &ApiBundleOwned) -> Option<f64> {
    if let ValueOwned::Numeric(number) = value {
        return Some(number.to_f64());
    }
    DynQuantity::from_value(value, ty, bundle)
        .map(|own| own.to_f64())
        .or_else(|| DynCount::from_value(value, ty, bundle).map(|own| own.value.to_f64()))
        .or_else(|| eventfull_field::counter_in(value, ty, bundle))
}
