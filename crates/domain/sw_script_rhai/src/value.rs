//! Values between the script and the app, and the arithmetic of quantities and times.

use crate::engine::{Failed, fail};
use rhai::{Blob, Dynamic, Engine, FLOAT, INT, ImmutableString, Map, Position};
use sw_api_types::{SessionSpan, SessionTime};
use sw_script::Value;
use sw_script::decimal::Decimal;
use ww_quantity::{DynQuantity, float_number, parse_quantity, whole_number};
use ww_si::Prefix;

/// Nanoseconds in a second.
const NANOS_PER_SECOND: f64 = 1e9;

/// `value` as the script holds it.
pub fn to_script(value: Value) -> Dynamic {
    match value {
        Value::Unit => Dynamic::UNIT,
        Value::Flag(flag) => flag.into(),
        Value::Integer(value) => value.into(),
        Value::Float(value) => value.into(),
        Value::Text(text) => text.into(),
        Value::Bytes(bytes) => Dynamic::from_blob(bytes),
        Value::List(values) => Dynamic::from_array(values.into_iter().map(to_script).collect()),
        Value::Map(fields) => {
            let fields: Map = fields.into_iter().map(|(name, value)| (name.into(), to_script(value))).collect();
            fields.into()
        }
        Value::Quantity(quantity) => Dynamic::from(quantity),
        Value::Time(at) => Dynamic::from(at),
    }
}

/// `value` of the script as the app takes it.
pub fn from_script(value: &Dynamic) -> Result<Value, String> {
    let value = value.flatten_clone();
    let kind = value.type_name();
    if value.is_unit() {
        return Ok(Value::Unit);
    }
    if let Ok(flag) = value.as_bool() {
        return Ok(Value::Flag(flag));
    }
    if let Ok(value) = value.as_int() {
        return Ok(Value::Integer(value));
    }
    if let Ok(value) = value.as_float() {
        return Ok(Value::Float(value));
    }
    if let Ok(letter) = value.as_char() {
        return Ok(Value::Text(letter.to_string()));
    }
    if value.is_string() {
        return Ok(Value::Text(value.to_string()));
    }
    if let Some(quantity) = value.clone().try_cast::<DynQuantity>() {
        return Ok(Value::Quantity(quantity));
    }
    if let Some(at) = value.clone().try_cast::<SessionTime>() {
        return Ok(Value::Time(at));
    }
    if let Some(bytes) = value.clone().try_cast::<Blob>() {
        return Ok(Value::Bytes(bytes));
    }
    if let Some(values) = value.clone().try_cast::<rhai::Array>() {
        return values.iter().map(from_script).collect::<Result<_, _>>().map(Value::List);
    }
    if let Some(fields) = value.try_cast::<Map>() {
        let fields = fields.iter().map(|(name, value)| Ok((name.to_string(), from_script(value)?)));
        return fields.collect::<Result<_, String>>().map(Value::Map);
    }
    Err(format!("a command takes no {kind}"))
}

/// How long `quantity` is.
pub fn span(quantity: &DynQuantity) -> Result<SessionSpan, String> {
    let second = parse_quantity("1 s", None)?.unit;
    let seconds = quantity.convert(&second)?.to_f64();
    // a float to an integer saturates: a longer time than the session's clock holds is its longest
    Ok(SessionSpan::new((seconds * NANOS_PER_SECOND).round() as i64))
}

/// `nanos` as a quantity in seconds.
fn seconds(nanos: i64) -> Result<DynQuantity, String> {
    let second = parse_quantity("1 s", None)?.unit;
    Ok(DynQuantity::new(Prefix::Nano, whole_number(nanos.into()), second))
}

/// `a` and `b` added, `b` negated for a difference: exact in decimal where the numbers allow it.
fn sum(a: &DynQuantity, b: &DynQuantity, is_minus: bool) -> Result<DynQuantity, String> {
    let same = b.convert(&a.unit)?;
    let own = a.convert(&a.unit)?;
    let whole = |quantity: &DynQuantity| Some((quantity.prefix.si()?.si_pow10()?, quantity.value.to_i128()?));
    if let (Some(own), Some(same)) = (Decimal::of(&own), Decimal::of(&same)) {
        let same = if is_minus { same.negated() } else { same };
        // two whole numbers of one prefix keep it: times in ns are exact beyond a float's digits
        let shared = whole(a).zip(whole(b)).filter(|((a, _), (b, _))| a == b).and_then(|_| a.prefix.si());
        if let Some(total) = own.plus(same) {
            if let Some((prefix, power)) = shared.and_then(|prefix| Some((prefix, prefix.si_pow10()?)))
                && let Some(digits) = total.at(i32::from(power))
            {
                return Ok(DynQuantity::new(prefix, whole_number(digits), a.unit.clone()));
            }
            if let Some(quantity) = total.quantity(&a.unit) {
                return Ok(quantity);
            }
        }
    }
    let same = if is_minus { -same.to_f64() } else { same.to_f64() };
    Ok(DynQuantity::new(Prefix::Unit, float_number(own.to_f64() + same), a.unit.clone()))
}

/// `a` against `b`; an error for two dimensions.
fn compared(a: &DynQuantity, b: &DynQuantity) -> Result<std::cmp::Ordering, String> {
    let difference = sum(a, b, true)?.to_f64();
    difference.partial_cmp(&0.0).ok_or_else(|| format!("{a} and {b} do not compare"))
}

fn at_call<T>(result: Result<T, String>) -> Result<T, Failed> {
    result.map_err(|why| fail(why, Position::NONE))
}

/// Gives `engine` the quantities and the times.
// TODO(SCR-1): products and quotients of quantities, and a quantity against a plain number
pub fn register(engine: &mut Engine) {
    type Q = DynQuantity;
    type T = SessionTime;
    engine.register_type_with_name::<Q>("quantity").register_type_with_name::<T>("time");
    engine.register_fn("q", |text: ImmutableString| at_call(parse_quantity(&text, None)));
    engine.register_fn("to_string", |quantity: &mut Q| format!("{quantity:#}"));
    engine.register_fn("to_debug", |quantity: &mut Q| format!("{quantity:#}"));
    engine.register_fn("value", |quantity: &mut Q| quantity.to_f64());
    engine.register_fn("+", |a: Q, b: Q| at_call(sum(&a, &b, false)));
    engine.register_fn("-", |a: Q, b: Q| at_call(sum(&a, &b, true)));
    engine.register_fn("<", |a: Q, b: Q| at_call(compared(&a, &b).map(std::cmp::Ordering::is_lt)));
    engine.register_fn("<=", |a: Q, b: Q| at_call(compared(&a, &b).map(std::cmp::Ordering::is_le)));
    engine.register_fn(">", |a: Q, b: Q| at_call(compared(&a, &b).map(std::cmp::Ordering::is_gt)));
    engine.register_fn(">=", |a: Q, b: Q| at_call(compared(&a, &b).map(std::cmp::Ordering::is_ge)));
    engine.register_fn("==", |a: Q, b: Q| at_call(compared(&a, &b).map(std::cmp::Ordering::is_eq)));
    engine.register_fn("!=", |a: Q, b: Q| at_call(compared(&a, &b).map(std::cmp::Ordering::is_ne)));

    engine.register_fn("to_string", |at: &mut T| format!("{} ns", at.raw()));
    engine.register_fn("to_debug", |at: &mut T| format!("{} ns", at.raw()));
    engine.register_fn("+", |at: T, by: Q| at_call(span(&by).map(|by| moved(at, by.get()))));
    engine.register_fn("-", |at: T, by: Q| at_call(span(&by).map(|by| moved(at, by.get().saturating_neg()))));
    engine.register_fn("-", |a: T, b: T| at_call(seconds(a.raw().saturating_sub(b.raw()))));
    engine.register_fn("<", |a: T, b: T| a.raw() < b.raw());
    engine.register_fn("<=", |a: T, b: T| a.raw() <= b.raw());
    engine.register_fn(">", |a: T, b: T| a.raw() > b.raw());
    engine.register_fn(">=", |a: T, b: T| a.raw() >= b.raw());
    engine.register_fn("==", |a: T, b: T| a.raw() == b.raw());
    engine.register_fn("!=", |a: T, b: T| a.raw() != b.raw());

    // the language's own `sleep` blocks the thread where no stop reaches it
    engine.register_fn("sleep", |_: INT| at_call::<()>(Err("sleep takes a time: sleep(q(\"1 s\"))".to_owned())));
    engine.register_fn("sleep", |_: FLOAT| at_call::<()>(Err("sleep takes a time: sleep(q(\"1 s\"))".to_owned())));
}

fn moved(at: SessionTime, by: i64) -> SessionTime {
    SessionTime::new(SessionSpan::new(at.raw().saturating_add(by)))
}
