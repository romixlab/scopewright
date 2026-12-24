//! Values between the script and the app, and the arithmetic of quantities and times.

use crate::engine::{Failed, fail};
use rhai::{Blob, Dynamic, Engine, FLOAT, INT, ImmutableString, Map, Position};
use std::time::Duration;
use sw_api_types::{SessionSpan, SessionTime};
use sw_script::Value;
use sw_script::decimal::Decimal;
use ww_quantity::{DynQuantity, float_number, parse_quantity, whole_number};
use ww_si::Prefix;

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
    if let Some(plain) = plain(&value) {
        return Ok(plain);
    }
    if let Some(values) = value.read_lock::<rhai::Array>() {
        return values.iter().map(from_script).collect::<Result<_, _>>().map(Value::List);
    }
    if let Some(fields) = value.read_lock::<Map>() {
        let fields = fields.iter().map(|(name, value)| Ok((name.to_string(), from_script(value)?)));
        return fields.collect::<Result<_, String>>().map(Value::Map);
    }
    app_type(&value).ok_or_else(|| format!("a command takes no {}", value.type_name()))
}

/// `value` when it is one of the language's own that holds no others.
fn plain(value: &Dynamic) -> Option<Value> {
    if value.is_unit() {
        return Some(Value::Unit);
    }
    if let Ok(flag) = value.as_bool() {
        return Some(Value::Flag(flag));
    }
    if let Ok(value) = value.as_int() {
        return Some(Value::Integer(value));
    }
    if let Ok(value) = value.as_float() {
        return Some(Value::Float(value));
    }
    if let Ok(letter) = value.as_char() {
        return Some(Value::Text(letter.to_string()));
    }
    if value.is_string() {
        return Some(Value::Text(value.to_string()));
    }
    value.read_lock::<Blob>().map(|bytes| Value::Bytes(bytes.clone()))
}

/// `value` when it is of a type the app gave the language.
fn app_type(value: &Dynamic) -> Option<Value> {
    let quantity = value.read_lock::<DynQuantity>().map(|quantity| Value::Quantity(quantity.clone()));
    quantity.or_else(|| value.read_lock::<SessionTime>().map(|at| Value::Time(*at)))
}

/// How long `quantity` is.
pub fn span(quantity: &DynQuantity) -> Result<SessionSpan, String> {
    let second = parse_quantity("1 s", None)?.unit;
    let seconds = quantity.convert(&second)?.to_f64();
    let length = Duration::try_from_secs_f64(seconds.abs()).map_err(|error| format!("{quantity} is no time to use: {error}"))?;
    // a longer time than the session's clock holds is its longest
    let long = SessionSpan::new(i64::try_from(length.as_nanos()).unwrap_or(i64::MAX));
    Ok(if seconds < 0.0 { SessionSpan::new(-long.get()) } else { long })
}

/// `span` as a quantity in seconds.
fn seconds(span: SessionSpan) -> Result<DynQuantity, String> {
    let second = parse_quantity("1 s", None)?.unit;
    Ok(DynQuantity::new(Prefix::Nano, whole_number(span.get().into()), second))
}

/// `a` and `b` added, `b` negated for a difference: exact in decimal where the numbers allow it.
fn sum(a: &DynQuantity, b: &DynQuantity, is_minus: bool) -> Result<DynQuantity, String> {
    let same = b.convert(&a.unit)?;
    let own = a.convert(&a.unit)?;
    if let (Some(own), Some(same)) = (Decimal::of(&own), Decimal::of(&same)) {
        let total = own.plus(if is_minus { same.negated() } else { same });
        if let Some(sum) = total.and_then(|total| exact(total, a, b)) {
            return Ok(sum);
        }
    }
    let same = if is_minus { -same.to_f64() } else { same.to_f64() };
    Ok(DynQuantity::new(Prefix::Unit, float_number(own.to_f64() + same), a.unit.clone()))
}

/// `total` in the unit of `a`. Two whole numbers of one prefix keep it: times in ns are exact beyond a float's digits.
fn exact(total: Decimal, a: &DynQuantity, b: &DynQuantity) -> Option<DynQuantity> {
    let whole = |quantity: &DynQuantity| {
        quantity.value.to_i128()?;
        quantity.prefix.si()?.si_pow10()
    };
    let shared = whole(a).filter(|power| whole(b) == Some(*power));
    let digits = shared.and_then(|power| total.at(i32::from(power)));
    match digits.zip(a.prefix.si()) {
        Some((digits, prefix)) => Some(DynQuantity::new(prefix, whole_number(digits), a.unit.clone())),
        None => total.quantity(&a.unit),
    }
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
    engine.register_fn("-", |a: T, b: T| at_call(seconds(SessionSpan::new(a.raw().saturating_sub(b.raw())))));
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
