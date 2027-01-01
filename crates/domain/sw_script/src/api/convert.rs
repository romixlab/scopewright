//! Between a script's values and the bytes of the API: what an argument takes, and what an answer holds.

use super::units::{count_symbol, plain_number, sent, unit_and_symbol, widened, with_unit};
use super::{CallFailed, direct};
use crate::check::args::is_whole;
use crate::decimal::{Decimal, NANO, kind_of, written};
use crate::host::Args;
use crate::value::{DEPTH_MAX, Value};
use serde_json::{Map, Value as Json};
use sw_api_types::{SessionSpan, SessionTime};
use ww_json::{ErrorKind, JsonError, Step};
use ww_quantity::{DynCount, DynQuantity, DynUnit, parse_quantity, point_of, same_quantity};
use ww_self::{ApiBundleOwned, ArgumentOwned, FieldOwned, FieldsOwned, FieldsValueOwned, TypeOwned, ValueOwned};
use ww_si::ww_numeric::{NumericAnyTypeOwned, NumericBaseType, NumericValue};

/// The origin of a [SessionTime] in a model.
const SESSION_ZERO: &str = "SessionZero";
/// Longest text of a script an error repeats, in letters.
pub(super) const TOLD_MAX: usize = 40;
/// Longest text of the codec an error repeats, in letters: it may hold a text of the script.
const CAUSE_MAX: usize = 300;

/// The bytes of the arguments `given` for `params`. A flattened argument's fields stand in its place, also by position.
/// A number without a unit is refused for a quantity: `5` must never go out as 5 mV. A count, an index and a ratio take
/// one.
pub(super) fn encoded(model: &ApiBundleOwned, params: &[ArgumentOwned], given: &Args) -> Result<Vec<u8>, CallFailed> {
    let fields = ArgumentOwned::as_fields(params, model).map_err(|error| CallFailed::Model(error.to_string()))?;
    let whole = match given {
        Args::Named(values) => match values.as_slice() {
            [(name, value)] if is_whole(params, name, matches!(value, Value::Map(_)), model) => {
                Some(Args::Positional(vec![Value::Map(values.clone())]))
            }
            _ => None,
        },
        _ => None,
    };
    let given = whole.as_ref().unwrap_or(given);
    if let Some(bytes) = direct::encoded(model, &fields, given) {
        return Ok(bytes);
    }
    by_codec(model, (params, &fields), given)
}

/// [encoded] by the JSON codec, which takes every value and says what is wrong with one.
fn by_codec(model: &ApiBundleOwned, (params, fields): (&[ArgumentOwned], &[FieldOwned]), given: &Args) -> Result<Vec<u8>, CallFailed> {
    let ty_of = |name: &String| fields.iter().find(|field| field.ident.as_ref() == Some(name)).map(|field| Place::Type(&field.ty));
    let named: Map<String, Json> = match given {
        Args::None => Map::new(),
        Args::Named(values) => values
            .iter()
            .map(|(name, value)| (name.clone(), sent(model, value, ty_of(name), DEPTH_MAX)))
            .collect(),
        Args::Positional(values) => {
            if values.len() > fields.len() {
                return Err(CallFailed::Answered(format!("it takes {} arguments, not {}", fields.len(), values.len())));
            }
            let placed = fields.iter().zip(values);
            let placed = placed.map(|(field, value)| (field.ident.clone(), sent(model, value, Some(Place::Type(&field.ty)), DEPTH_MAX)));
            placed.filter_map(|(name, value)| Some((name?, value))).collect()
        }
    };
    let values = ww_json::Codec::new(model).strict_units().args_from_json(&Json::Object(named), params);
    let values: Vec<ValueOwned> = values
        .map_err(|error| wrong_argument(model, fields, given, error))?
        .into_iter()
        .map(widened)
        .collect();
    ValueOwned::ser_args_dyn(&values, params, model).map_err(|error| CallFailed::Model(error.to_string()))
}

/// The bytes of `value` as one of type `ty`, for a write to the property at `path`. It takes a number as [encoded] does.
pub(super) fn item(model: &ApiBundleOwned, path: &str, ty: &TypeOwned, value: &Value) -> Result<Vec<u8>, CallFailed> {
    let fitting = fitting(model, path, ty, value)?;
    fitting.ser_shrink_wrap_dyn(ty, model).map_err(|error| CallFailed::Model(error.to_string()))
}

/// The bytes of `value` as an item of the sink at `path`, whose items are of type `ty`: bytes go out without their length.
pub(super) fn sink_item(model: &ApiBundleOwned, path: &str, ty: &TypeOwned, value: &Value) -> Result<Vec<u8>, CallFailed> {
    let fitting = fitting(model, path, ty, value)?;
    sw_tree::value::encode_item(&fitting, ty, model).map_err(|error| CallFailed::Model(error.to_string()))
}

/// `value` as one of type `ty`, for the item at `path`.
fn fitting(model: &ApiBundleOwned, path: &str, ty: &TypeOwned, value: &Value) -> Result<ValueOwned, CallFailed> {
    let json = sent(model, value, Some(Place::Type(ty)), DEPTH_MAX);
    let fitting = ww_json::Codec::new(model).strict_units().from_json(&json, ty).map_err(|error| {
        let name = path.rsplit('.').next().unwrap_or(path);
        let told = told(model, name, &error, &error.path.steps, Some((value, ty)));
        CallFailed::Argument { told, cause: error }
    })?;
    Ok(widened(fitting))
}

/// `cause` in a script's words: which of `fields` it is about, what that takes and what `given` has for it.
fn wrong_argument(model: &ApiBundleOwned, fields: &[FieldOwned], given: &Args, cause: JsonError) -> CallFailed {
    let Some((Step::Field(name), steps)) = cause.path.steps.split_first() else {
        return CallFailed::Argument {
            told: format!("its arguments: {}", clipped(&cause.kind.to_string(), CAUSE_MAX)),
            cause,
        };
    };
    let at = fields.iter().position(|field| field.ident.as_ref() == Some(name));
    let value = match given {
        Args::None => None,
        Args::Positional(values) => at.and_then(|at| values.get(at)),
        Args::Named(values) => values.iter().find(|(given, _)| given == name).map(|(_, value)| value),
    };
    let ty = at.and_then(|at| fields.get(at)).map(|field| &field.ty);
    CallFailed::Argument { told: told(model, name, &cause, steps, value.zip(ty)), cause }
}

/// What is wrong at `steps` below the argument `name`, which got `given`.
fn told(model: &ApiBundleOwned, name: &str, cause: &JsonError, steps: &[Step], given: Option<(&Value, &TypeOwned)>) -> String {
    let mut path = name.to_owned();
    for step in steps {
        path.push_str(&match step {
            Step::Field(name) => format!(".{name}"),
            Step::Index(index) => format!("[{index}]"),
        });
    }
    let wrong = given.and_then(|(value, ty)| {
        let value = steps.iter().try_fold(value, inner_value)?;
        let ty = steps.iter().try_fold(Place::Type(ty), |place, step| place.inner(step, model, DEPTH_MAX))?.ty()?;
        Some((
            expected(model, value, ty, &cause.kind)?,
            described(value),
            with_unit(model, value, ty).unwrap_or_default(),
        ))
    });
    match wrong {
        Some((expected, described, example)) => format!("`{path}` takes {expected}, this is {described}{example}"),
        None => format!("`{path}`: {}", clipped(&cause.kind.to_string(), CAUSE_MAX)),
    }
}

/// What a value of type `ty` is in words, when `value` is of another kind; `None` for a value that is only too large.
fn expected(model: &ApiBundleOwned, value: &Value, ty: &TypeOwned, cause: &ErrorKind) -> Option<String> {
    let measured = bare(ty, model)?;
    if is_time(measured, model) {
        return (!matches!(value, Value::Time(_))).then(|| "a time of the session".to_owned());
    }
    if let Some((unit, _)) = unit_and_symbol(model, measured) {
        let takes_number = unit.symbol().is_empty() || count_symbol(model, measured).is_some();
        let fits = is_of(value, &unit) || (takes_number && plain_number(value).is_some());
        return (!fits).then(|| kind_of(&unit));
    }
    match (cause, value) {
        (ErrorKind::WrongType { expected, .. }, _) => Some(expected.clone()),
        // it went out as a text, and the codec speaks of that text
        (_, Value::Quantity(_) | Value::Time(_)) => Some(format!("a value of {}", held(ty, model)?.human_name(false, model).ok()?)),
        _ => None,
    }
}

/// Whether `value` is a quantity `unit` can hold.
fn is_of(value: &Value, unit: &DynUnit) -> bool {
    match value {
        Value::Quantity(quantity) => same_quantity(&quantity.unit, unit),
        Value::Text(text) => parse_quantity(text, None).is_ok_and(|quantity| same_quantity(&quantity.unit, unit)),
        _ => false,
    }
}

/// The first `letters` of `text`.
fn clipped(text: &str, letters: usize) -> String {
    text.chars().take(letters).collect()
}

/// `value` in a few words.
fn described(value: &Value) -> String {
    match value {
        Value::Unit => "nothing".to_owned(),
        Value::Flag(flag) => format!("a flag ({flag})"),
        Value::Integer(number) => format!("a number ({number})"),
        Value::Float(number) => format!("a number ({number})"),
        Value::Text(text) => format!("a text (`{}`)", clipped(text, TOLD_MAX)),
        Value::Bytes(_) => "bytes".to_owned(),
        Value::List(_) => "a list".to_owned(),
        Value::Map(_) => "a map".to_owned(),
        Value::Quantity(quantity) => format!("{} ({})", kind_of(&quantity.unit), written(quantity)),
        Value::Time(_) => "a time of the session".to_owned(),
    }
}

fn inner_value<'v>(value: &'v Value, step: &Step) -> Option<&'v Value> {
    match (value, step) {
        (Value::Map(fields), Step::Field(name)) => fields.iter().find(|(field, _)| field == name).map(|(_, value)| value),
        (Value::List(values), Step::Index(index)) => values.get(*index),
        _ => None,
    }
}

/// Where a path has got to in a type.
#[derive(Clone, Copy)]
pub(super) enum Place<'m> {
    Type(&'m TypeOwned),
    /// The fields of a variant.
    Fields(&'m FieldsOwned),
}

impl<'m> Place<'m> {
    /// The place `step` leads to; `None` where the type has none, and below `depth` types that only wrap another.
    pub(super) fn inner(self, step: &Step, model: &'m ApiBundleOwned, depth: usize) -> Option<Self> {
        let below = depth.checked_sub(1)?;
        let ty = match self {
            Self::Fields(fields) => return Self::in_fields(fields, step, model, below),
            Self::Type(ty) => held(ty, model)?,
        };
        match (ty, step) {
            (TypeOwned::Struct(item), step) => Self::in_fields(&item.fields, step, model, below),
            (TypeOwned::Enum(item), Step::Field(name)) => {
                let variant = item.variants.iter().find(|variant| variant.ident == *name);
                variant.map(|variant| Self::Fields(&variant.fields))
            }
            (TypeOwned::Vec(ty) | TypeOwned::Series(ty) | TypeOwned::Array { ty, .. }, Step::Index(_)) => Some(Self::Type(ty)),
            (TypeOwned::Tuple(types), Step::Index(index)) => types.get(*index).map(Self::Type),
            _ => None,
        }
    }

    /// The field `step` leads to.
    fn in_fields(fields: &'m FieldsOwned, step: &Step, model: &'m ApiBundleOwned, depth: usize) -> Option<Self> {
        match (fields, step) {
            (FieldsOwned::Named(fields), Step::Field(name)) => {
                fields.iter().find(|field| field.ident.as_ref() == Some(name)).map(|field| Self::Type(&field.ty))
            }
            (FieldsOwned::Unnamed(fields), step) => match (fields.as_slice(), step) {
                // one field without a name is the value itself
                ([field], step) => Self::Type(&field.ty).inner(step, model, depth),
                (fields, Step::Index(index)) => fields.get(*index).map(|field| Self::Type(&field.ty)),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn ty(self) -> Option<&'m TypeOwned> {
        match self {
            Self::Type(ty) => Some(ty),
            Self::Fields(FieldsOwned::Unnamed(fields)) => fields.first().filter(|_| fields.len() == 1).map(|field| &field.ty),
            Self::Fields(_) => None,
        }
    }
}

/// The type of the value `ty` holds: without its option, its length limit and its box.
fn held<'m>(ty: &'m TypeOwned, model: &'m ApiBundleOwned) -> Option<&'m TypeOwned> {
    let mut ty = ty;
    for _ in 0..DEPTH_MAX {
        ty = match ty.get_in_line(model).ok()? {
            TypeOwned::Option { some_ty } => some_ty,
            TypeOwned::MaxLen { ty, .. } | TypeOwned::Box(ty) => ty,
            other => return Some(other),
        };
    }
    None
}

/// The type of the value `ty` holds, as [held], also out of a struct that only gives one field a name.
pub(super) fn bare<'m>(ty: &'m TypeOwned, model: &'m ApiBundleOwned) -> Option<&'m TypeOwned> {
    let mut ty = held(ty, model)?;
    for _ in 0..DEPTH_MAX {
        let TypeOwned::Struct(item) = ty else { return Some(ty) };
        // a quantity, a count and an index are structs of a generic type
        let (None, FieldsOwned::Unnamed(fields)) = (&item.instance_of, &item.fields) else {
            return Some(ty);
        };
        let [field] = fields.as_slice() else { return Some(ty) };
        ty = held(&field.ty, model)?;
    }
    None
}

/// Whether `ty` is a [SessionTime].
pub(super) fn is_time(ty: &TypeOwned, model: &ApiBundleOwned) -> bool {
    point_of(ty, model).is_some_and(|(origin, _)| origin.id.name == SESSION_ZERO)
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::fake_table;
    use crate::table::Table;
    use ww_self::ApiItemKindOwned;

    fn number(base: NumericBaseType) -> TypeOwned {
        TypeOwned::NumericAny(NumericAnyTypeOwned::Base(base))
    }

    fn quantity(text: &str) -> Value {
        Value::quantity(parse_quantity(text, None).expect("a quantity"))
    }

    /// The model and the arguments of the command at `path`.
    fn command<'t>(table: &'t Table, path: &str) -> (&'t ApiBundleOwned, &'t [ArgumentOwned]) {
        let command = table.find(path).expect(path).command;
        let args = match &command.item.kind {
            ApiItemKindOwned::Method { args, .. } => args.as_slice(),
            kind => kind.as_stream_fn().expect("a method or a stream").args,
        };
        (command.model.as_ref(), args)
    }

    /// `value` as an argument of type `ty`, and read back.
    fn there_and_back(model: &ApiBundleOwned, ty: &TypeOwned, value: &Value) -> Value {
        let bytes = item(model, "it", ty, value).unwrap_or_else(|error| panic!("{value:?}: {error}"));
        let read_back = ValueOwned::des_shrink_wrap_dyn(&bytes, ty, model).expect("it decodes");
        read(model, ty, &read_back).expect("a script reads it")
    }

    fn refused(path: &str, given: &Args) -> String {
        let table = fake_table();
        let (model, params) = command(&table, path);
        encoded(model, params, given).expect_err(path).to_string()
    }

    fn map(fields: &[(&str, Value)]) -> Value {
        Value::Map(fields.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect())
    }

    /// A reference to a track as a script gets one.
    fn track() -> Value {
        let run = map(&[
            ("record", Value::Bytes((1..17).collect())),
            ("nonce", Value::Text(u64::MAX.to_string())),
        ]);
        map(&[("run", run), ("track", Value::Integer(300))])
    }

    /// What is written past the codec for `path`, held against what the codec writes; `None` when it is left to that.
    fn directly(path: &str, given: &[(&str, Value)]) -> Option<Vec<u8>> {
        let table = fake_table();
        let (model, params) = command(&table, path);
        let fields = ArgumentOwned::as_fields(params, model).expect("fields");
        let given = Args::Named(given.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect());
        let bytes = direct::encoded(model, &fields, &given);
        if let Some(bytes) = &bytes {
            assert_eq!(Some(bytes), by_codec(model, (params, &fields), &given).ok().as_ref(), "{path}: {given:?}");
        }
        bytes
    }

    #[test]
    fn a_long_list_goes_past_the_codec_with_the_same_bytes() {
        let track = track();
        let time = |nanos: i64| Value::Time(SessionTime::new(SessionSpan::new(nanos)));
        for at in [Value::Unit, time(1_500_000_001), time(-20)] {
            let levels = Value::Bytes((0..=255).collect());
            assert!(directly("capture.append_levels", &[("track", track.clone()), ("levels", levels), ("at", at.clone())]).is_some());
            let whole = (0..200_i32).map(|n| {
                if n % 3 == 0 {
                    Value::Integer(n.into())
                } else {
                    Value::Float(f64::from(n) / 7.0)
                }
            });
            let values = Value::List(whole.collect());
            assert!(directly("capture.append_samples", &[("track", track.clone()), ("values", values), ("at", at)]).is_some());
        }
        let frame = |n: i64| {
            let data = Value::Bytes(vec![7; usize::try_from(n % 9).expect("few")]);
            map(&[("data", data), ("id", Value::Integer(n)), ("at", time(n * 1_000_003))])
        };
        let frames = Value::List((0..200).map(frame).collect());
        assert!(directly("capture.append_frames", &[("track", track), ("frames", frames)]).is_some());
    }

    #[test]
    fn what_a_long_list_may_not_hold_is_left_to_the_codec() {
        let samples = |values: Vec<Value>| {
            directly(
                "capture.append_samples",
                &[("track", track()), ("values", Value::List(values)), ("at", Value::Unit)],
            )
        };
        assert!(samples(vec![Value::Float(0.5); 10]).is_none(), "a short one is not worth it");
        for wrong in [quantity("1 V"), Value::Text("one".to_owned())] {
            let told = format!("{wrong:?}");
            let mut values = vec![Value::Float(0.5); 100];
            values.push(wrong);
            assert!(samples(values).is_none(), "{told}");
        }
        let mut read = vec![Value::Float(0.5); 100];
        read.push(Value::Text("1".to_owned()));
        assert!(samples(read).is_some(), "the codec reads a number of it, so its bytes go in between");
        assert!(samples(vec![Value::Float(0.5); 1_000_000]).is_none(), "longer than the command takes");
        let levels = Value::List((0..100).map(|n| Value::Integer(if n == 60 { 256 } else { 1 })).collect());
        assert!(directly("capture.append_levels", &[("track", track()), ("levels", levels), ("at", Value::Unit)]).is_none());
    }

    #[test]
    fn every_kind_of_value_comes_back_as_it_went() {
        let table = fake_table();
        let (model, cursor) = command(&table, "view.set_cursor");
        let time = &cursor.get(1).expect("the time").ty;
        let list = |ty: TypeOwned| TypeOwned::Vec(Box::new(ty));
        let maybe = |ty: TypeOwned| TypeOwned::Option { some_ty: Box::new(ty) };
        let at = SessionTime::new(SessionSpan::new(1_500_000_001));
        let table: [(TypeOwned, Value); 15] = [
            (TypeOwned::Bool, Value::Flag(true)),
            (number(NumericBaseType::I64), Value::Integer(i64::MIN)),
            (number(NumericBaseType::I64), Value::Integer(i64::MAX)),
            (number(NumericBaseType::I8), Value::Integer(-5)),
            (number(NumericBaseType::U64), Value::Text(u64::MAX.to_string())),
            (number(NumericBaseType::F64), Value::Float(0.1)),
            (number(NumericBaseType::F32), Value::Float(1.65)),
            (TypeOwned::String, Value::Text("3.3 V".to_owned())),
            (list(number(NumericBaseType::U8)), Value::Bytes(vec![0, 127, 255])),
            (list(number(NumericBaseType::U16)), Value::List(vec![Value::Integer(1), Value::Integer(65_535)])),
            (maybe(TypeOwned::Bool), Value::Unit),
            (maybe(TypeOwned::Bool), Value::Flag(false)),
            (
                TypeOwned::Tuple(vec![TypeOwned::Bool, TypeOwned::String]),
                Value::List(vec![Value::Flag(true), Value::Text(String::new())]),
            ),
            (time.clone(), Value::Time(at)),
            (time.clone(), Value::Unit),
        ];
        for (ty, value) in &table {
            assert_eq!(there_and_back(model, ty, value), *value, "{ty:?}");
        }
    }

    #[test]
    fn a_length_of_time_in_any_prefix_stands_for_a_time_of_the_session() {
        let table = fake_table();
        let (model, cursor) = command(&table, "view.set_cursor");
        let time = &cursor.get(1).expect("the time").ty;
        for text in ["5 ms", "0.005 s", "5000 µs", "5000000 ns"] {
            let at = Value::Time(SessionTime::new(SessionSpan::new(5_000_000)));
            assert_eq!(there_and_back(model, time, &quantity(text)), at, "{text}");
        }
    }

    #[test]
    fn a_map_and_an_enum_come_back_with_their_times() {
        let table = fake_table();
        let (model, params) = command(&table, "capture.measure");
        let time = |nanos: i64| Value::Time(SessionTime::new(SessionSpan::new(nanos)));
        let range = Value::Map(vec![("start".to_owned(), time(-20)), ("end".to_owned(), time(5_000_000_000))]);
        assert_eq!(there_and_back(model, &params.get(1).expect("the range").ty, &range), range);
        let measure = Value::Text("Mean".to_owned());
        assert_eq!(there_and_back(model, &params.get(2).expect("the measure").ty, &measure), measure);
    }

    #[test]
    fn a_quantity_comes_back_as_a_quantity_in_any_prefix() {
        let table = fake_table();
        let (model, params) = command(&table, "capture.live");
        let every = &params.get(1).expect("the interval").ty;
        for text in ["250 ms", "0.25 s", "250000 µs"] {
            let Value::Quantity(back) = there_and_back(model, every, &quantity(text)) else {
                panic!("{text} is no quantity")
            };
            assert_eq!(written(&back), "0.25 s", "{text}");
        }
    }

    #[test]
    fn a_wrong_kind_names_the_argument_what_it_takes_and_what_came() {
        let given = |every: Value| Args::Positional(vec![Value::List(Vec::new()), every]);
        let error = refused("capture.live", &given(quantity("5 mA")));
        assert_eq!(error, "`every` takes a time, this is a current (5 mA)");
        let error = refused("capture.live", &given(Value::Flag(true)));
        assert!(error.ends_with("this is a flag (true)"), "{error}");
        let error = refused("capture.live", &Args::Named(vec![("evrey".to_owned(), quantity("1 s"))]));
        assert!(error.contains("no field `evrey`"), "{error}");
    }

    #[test]
    fn a_number_without_a_unit_is_refused_for_a_quantity_with_an_example() {
        let given = |every: Value| Args::Positional(vec![Value::List(Vec::new()), every]);
        for (number, described) in [(Value::Integer(5), "a number (5)"), (Value::Text("5".to_owned()), "a text (`5`)")] {
            let error = refused("capture.live", &given(number));
            assert!(
                error.starts_with(&format!("`every` takes a time, this is {described}: write its unit, `q(\"5 ")),
                "{error}"
            );
            assert!(error.ends_with("s\")`"), "{error}");
        }
        let range = Value::Map(vec![("start".to_owned(), Value::Integer(5)), ("end".to_owned(), Value::Integer(9))]);
        let error = refused("view.show", &Args::Named(vec![("range".to_owned(), range)]));
        assert_eq!(
            error,
            "`range.start` takes a time of the session, this is a number (5): write its unit, `q(\"5 s\")`"
        );
    }

    #[test]
    fn a_number_for_a_quantity_is_refused_as_a_property_and_inside_a_list_and_an_option() {
        let table = fake_table();
        let (model, params) = command(&table, "capture.live");
        let every = params.get(1).expect("the interval").ty.clone();
        assert!(item(model, "x.every", &every, &Value::Integer(5)).is_err(), "alone");
        let list = TypeOwned::Vec(Box::new(TypeOwned::Option { some_ty: Box::new(every) }));
        let error = item(model, "x.steps", &list, &Value::List(vec![quantity("1 s"), Value::Float(0.5)])).expect_err("the second is plain");
        assert!(
            error.to_string().starts_with("`steps[1]` takes a time, this is a number (0.5): write its unit"),
            "{error}"
        );
    }

    #[test]
    fn an_index_takes_a_number_without_a_unit() {
        let table = fake_table();
        let (model, params) = command(&table, "session.set_colour");
        let index = params.get(1).expect("the index").ty.clone();
        for value in [Value::Integer(3), Value::Text("3".to_owned())] {
            assert_eq!(there_and_back(model, &index, &value), Value::Integer(3), "{value:?}");
        }
        let list = TypeOwned::Vec(Box::new(TypeOwned::Option { some_ty: Box::new(index.clone()) }));
        let values = Value::List(vec![Value::Integer(0), Value::Unit, Value::Integer(4)]);
        assert_eq!(there_and_back(model, &list, &values), values, "inside a list");
        assert!(item(model, "x.index", &index, &Value::Integer(256)).is_err(), "one too large for it");
    }

    #[test]
    fn a_map_with_the_one_field_named_as_its_argument_goes_out_whole() {
        let table = fake_table();
        let (model, params) = command(&table, "capture.create_tracks");
        let field = |name: &str, value: Value| (name.to_owned(), value);
        let text = |text: &str| Value::Text(text.to_owned());
        let track = Value::Map(vec![field("name", text("rail")), field("kind", text("State")), field("unit", text("V"))]);
        let tracks = field("tracks", Value::List(vec![track]));
        let sent = |given: Args| encoded(model, params, &given).expect("it is right");
        let short = sent(Args::Named(vec![tracks.clone()]));
        let whole = Value::Map(vec![field("tape", Value::Unit), tracks.clone()]);
        assert_eq!(short, sent(Args::Positional(vec![whole])), "as with its other field");
        assert_eq!(short, sent(Args::Named(vec![field("tracks", Value::Map(vec![tracks]))])), "and by its name");
    }

    #[test]
    fn the_fields_of_a_flattened_argument_go_by_position_and_by_name() {
        let table = fake_table();
        let (model, params) = command(&table, "capture.measure");
        let range = params.get(1).expect("the range").ty.clone();
        let flat = [ArgumentOwned::new("range".to_owned(), range, None, true)];
        let at = |nanos: i64| Value::Time(SessionTime::new(SessionSpan::new(nanos)));
        let by_place = encoded(model, &flat, &Args::Positional(vec![at(5), at(9)])).expect("by position");
        let named = Args::Named(vec![("end".to_owned(), at(9)), ("start".to_owned(), at(5))]);
        assert_eq!(by_place, encoded(model, &flat, &named).expect("by name"));
        let error = encoded(model, &flat, &Args::Positional(vec![at(5), Value::Flag(true)])).expect_err("a flag is no time");
        assert_eq!(error.to_string(), "`end` takes a time of the session, this is a flag (true)");
        let error = encoded(model, &flat, &Args::Positional(vec![at(5), at(9), at(9)])).expect_err("one too many");
        assert!(error.to_string().contains("takes 2 arguments, not 3"), "{error}");
    }

    #[test]
    fn a_wrong_value_inside_a_map_is_named_by_its_path() {
        let range = Value::Map(vec![("start".to_owned(), Value::Flag(true)), ("end".to_owned(), Value::Flag(true))]);
        let error = refused("view.show", &Args::Named(vec![("range".to_owned(), range)]));
        assert_eq!(error, "`range.start` takes a time of the session, this is a flag (true)");
    }

    #[test]
    fn a_number_out_of_range_is_refused_and_keeps_its_cause() {
        let table = fake_table();
        let (model, _) = command(&table, "capture.live");
        let error = item(model, "x.level", &number(NumericBaseType::U8), &Value::Integer(256)).expect_err("too large");
        assert!(error.to_string().starts_with("`level`: "), "{error}");
        assert!(std::error::Error::source(&error).is_some(), "the codec's own error stays");
    }

    #[test]
    fn a_long_text_is_cut_in_an_error() {
        let error = refused("capture.live", &Args::Positional(vec![Value::List(Vec::new()), Value::Text("é".repeat(10_000))]));
        assert!(error.len() < 200, "{} bytes", error.len());
    }
}
