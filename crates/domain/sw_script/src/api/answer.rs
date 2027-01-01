//! What a script sees of an answer's value.

use super::CallFailed;
use super::convert::is_time;
use crate::decimal::{Decimal, NANO};
use crate::value::{DEPTH_MAX, Value};
use sw_api_types::{SessionSpan, SessionTime};
use ww_quantity::{DynCount, DynQuantity};
use ww_self::{ApiBundleOwned, FieldsOwned, FieldsValueOwned, TypeOwned, ValueOwned};
use ww_si::ww_numeric::{NumericAnyTypeOwned, NumericBaseType, NumericValue};

/// `value` of type `ty` as a script sees it, nothing lost: quantities, times and bytes stay what they are at any
/// depth. What lies below [DEPTH_MAX] is cut to [Value::Unit].
pub(super) fn read(model: &ApiBundleOwned, ty: &TypeOwned, value: &ValueOwned) -> Result<Value, CallFailed> {
    within(model, ty, value, DEPTH_MAX)
}

fn within(model: &ApiBundleOwned, ty: &TypeOwned, value: &ValueOwned, depth: usize) -> Result<Value, CallFailed> {
    let Some(below) = depth.checked_sub(1) else {
        return Ok(Value::Unit);
    };
    let ty = ty.get_in_line(model).map_err(|error| CallFailed::Model(error.to_string()))?;
    if let Some(measured) = measured(model, ty, value) {
        return Ok(measured);
    }
    match ty {
        TypeOwned::MaxLen { ty, .. } | TypeOwned::Box(ty) => within(model, ty, value, below),
        ty => holding(model, ty, value, below),
    }
}

/// `value` with the values it holds, each read with `depth` levels.
fn holding(model: &ApiBundleOwned, ty: &TypeOwned, value: &ValueOwned, depth: usize) -> Result<Value, CallFailed> {
    match (value, ty) {
        (ValueOwned::Vec(values), TypeOwned::Vec(ty) | TypeOwned::Series(ty))
        | (ValueOwned::Array(values), TypeOwned::Array { ty, .. }) => read_list(model, ty, values, depth),
        (ValueOwned::Tuple(values), TypeOwned::Tuple(types)) => {
            let values = values.iter().zip(types).map(|(value, ty)| within(model, ty, value, depth));
            values.collect::<Result<_, _>>().map(Value::List)
        }
        (ValueOwned::Struct { fields }, TypeOwned::Struct(item)) => read_fields(model, &item.fields, fields, depth),
        (ValueOwned::Enum { variant, fields: FieldsValueOwned::Unit }, _) => Ok(Value::Text(variant.clone())),
        (ValueOwned::Enum { variant, fields }, TypeOwned::Enum(item)) => {
            let unknown = || CallFailed::Model(format!("{} has no {variant}", item.ident));
            let known = item.variants.iter().find(|known| known.ident == *variant).ok_or_else(unknown)?;
            read_fields(model, &known.fields, fields, depth).map(|value| named(variant, value))
        }
        (ValueOwned::Option(value), TypeOwned::Option { some_ty }) => {
            value.as_ref().map_or(Ok(Value::Unit), |value| within(model, some_ty, value, depth))
        }
        (ValueOwned::Result(result), TypeOwned::Result { ok_ty, err_ty }) => result.as_ref().map_or_else(
            |error| within(model, err_ty, error, depth).map(|error| named("Err", error)),
            |value| within(model, ok_ty, value, depth).map(|value| named("Ok", value)),
        ),
        (value, ty) => plain(model, ty, value),
    }
}

/// `value` as the field `name`, alone in a map.
fn named(name: &str, value: Value) -> Value {
    Value::Map(vec![(name.to_owned(), value)])
}

/// `values`, each of type `ty`: as bytes when they are.
fn read_list(model: &ApiBundleOwned, ty: &TypeOwned, values: &[ValueOwned], depth: usize) -> Result<Value, CallFailed> {
    if let Some(bytes) = bytes(model, ty, values) {
        return Ok(Value::Bytes(bytes));
    }
    let values = values.iter().map(|value| within(model, ty, value, depth));
    values.collect::<Result<_, _>>().map(Value::List)
}

/// `value`, which holds no others.
fn plain(model: &ApiBundleOwned, ty: &TypeOwned, value: &ValueOwned) -> Result<Value, CallFailed> {
    match value {
        // a float goes through JSON below: an f32 becomes the number a person wrote
        ValueOwned::Numeric(value) if !(value.is_float() && value.to_f64().is_finite()) => Ok(number(value)),
        ValueOwned::Raw(bytes) => Ok(Value::Bytes(bytes.clone())),
        ValueOwned::Range(range) => Ok(Value::List(vec![number(&range.start), number(&range.end)])),
        ValueOwned::RangeInclusive(range) => Ok(Value::List(vec![number(range.start()), number(range.end())])),
        value => ww_json::Codec::new(model)
            .scaled()
            .to_json(value, ty)
            .map(Value::from_json)
            .map_err(CallFailed::Value),
    }
}

/// The fields of a struct or a variant: by name in the order of the type, one without a name as itself.
fn read_fields(model: &ApiBundleOwned, types: &FieldsOwned, values: &FieldsValueOwned, depth: usize) -> Result<Value, CallFailed> {
    match (values, types) {
        (FieldsValueOwned::Named(values), FieldsOwned::Named(types)) => {
            let known = types.iter().filter(|field| !field.is_flag()).filter_map(|field| {
                let name = field.ident.as_ref()?;
                let (_, value) = values.iter().find(|(given, _)| given == name)?;
                Some(within(model, &field.ty, value, depth).map(|value| (name.clone(), value)))
            });
            known.collect::<Result<_, _>>().map(Value::Map)
        }
        (FieldsValueOwned::Unnamed(values), FieldsOwned::Unnamed(types)) => match (values.as_slice(), types.as_slice()) {
            ([value], [field]) => within(model, &field.ty, value, depth),
            (values, types) => {
                let values = values.iter().zip(types).map(|(value, field)| within(model, &field.ty, value, depth));
                values.collect::<Result<_, _>>().map(Value::List)
            }
        },
        (FieldsValueOwned::Unit, _) => Ok(Value::Unit),
        _ => Err(CallFailed::Model("fields do not match their type".to_owned())),
    }
}

/// `value` when `ty` has a unit: a time of the session, a quantity, or the number of an index.
fn measured(model: &ApiBundleOwned, ty: &TypeOwned, value: &ValueOwned) -> Option<Value> {
    if let Some(quantity) = DynQuantity::from_value(value, ty, model) {
        let nanos = || i64::try_from(Decimal::of(&quantity)?.at(NANO)?).ok();
        let time = is_time(ty, model).then(nanos).flatten();
        return Some(match time {
            Some(nanos) => Value::Time(SessionTime::new(SessionSpan::new(nanos))),
            None => Value::quantity(quantity),
        });
    }
    DynCount::from_value(value, ty, model).map(|count| number(&count.value))
}

/// `value` as the script's own kind of number: a whole one that 64 bits do not hold as its digits, which a command
/// reads as well.
fn number(value: &NumericValue) -> Value {
    match (value, value.to_i128()) {
        (NumericValue::U128(digits), _) => i64::try_from(*digits).map_or_else(|_wide| Value::Text(digits.to_string()), Value::Integer),
        (_, Some(digits)) => i64::try_from(digits).map_or_else(|_wide| Value::Text(digits.to_string()), Value::Integer),
        (_, None) => Value::Float(value.to_f64()),
    }
}

/// `values` as bytes, when `ty` is a byte.
fn bytes(model: &ApiBundleOwned, ty: &TypeOwned, values: &[ValueOwned]) -> Option<Vec<u8>> {
    let TypeOwned::NumericAny(NumericAnyTypeOwned::Base(NumericBaseType::U8)) = ty.get_in_line(model).ok()? else {
        return None;
    };
    let bytes = values.iter().map(|value| match value {
        ValueOwned::Numeric(NumericValue::U8(byte)) => Some(*byte),
        _ => None,
    });
    bytes.collect()
}
