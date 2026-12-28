//! Values between the script and the app, and the arithmetic of quantities and times.

use crate::engine::{Failed, fail};
use rhai::{Blob, Dynamic, Engine, FLOAT, INT, ImmutableString, Map, Position};
use std::cmp::Ordering;
use std::time::Duration;
use sw_api_types::{SessionSpan, SessionTime};
use sw_script::Value;
use sw_script::decimal::{Decimal, NANO, Worked, finite, in_unit, inverse, kind_of, number_of, product, scaled, sum, written};
use sw_script::value::{DEPTH_MAX, time_text};
use ww_quantity::{DynQuantity, parse_quantity, same_quantity, whole_number};
use ww_si::Prefix;
use ww_si::ww_numeric::NumericValue;

/// Longest text of a quantity or a unit, in bytes.
const TEXT_MAX: usize = 64;
/// Largest value a command is given, in the bytes it takes in memory: its parts at every level, its texts and blobs.
const SIZE_BYTES_MAX: usize = 64_000_000;
/// What a value of a list takes, in bytes.
const PART: usize = size_of::<Value>();
/// What a field of a map takes beside the text of its name, in bytes.
const FIELD: usize = size_of::<(String, Value)>();
/// Each operator of two floats, its assignment, and what it computes.
const FLOATS: [(&str, &str, fn(FLOAT, FLOAT) -> FLOAT); 6] = [
    ("+", "+=", |a, b| a + b),
    ("-", "-=", |a, b| a - b),
    ("*", "*=", |a, b| a * b),
    ("/", "/=", |a, b| a / b),
    ("%", "%=", |a, b| a % b),
    ("**", "**=", FLOAT::powf),
];
/// The language's functions of a float whose result may be no number.
const FUNCTIONS: [(&str, fn(FLOAT) -> FLOAT); 11] = [
    ("sqrt", FLOAT::sqrt),
    ("exp", FLOAT::exp),
    ("ln", FLOAT::ln),
    ("log", FLOAT::log10),
    ("asin", FLOAT::asin),
    ("acos", FLOAT::acos),
    ("acosh", FLOAT::acosh),
    ("atanh", FLOAT::atanh),
    ("sinh", FLOAT::sinh),
    ("cosh", FLOAT::cosh),
    ("to_degrees", FLOAT::to_degrees),
];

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
        Value::Quantity(quantity) => Dynamic::from(*quantity),
        Value::Time(at) => Dynamic::from(at),
    }
}

/// What the next item of a stream or a track is once that ended, the word of `capture.wait_item` for it. `()` says that
/// none came in time.
pub const ENDED: &str = "Ended";

/// `value` of the script as the app takes it. Values the script shares, such as those a closure captured, are copied
/// at every level.
pub fn from_script(value: &Dynamic) -> Result<Value, String> {
    from_within(value, DEPTH_MAX, &mut { SIZE_BYTES_MAX })
}

/// `value` with at most `depth` levels, its size taken from `left`. A shared list may hold itself, even twice.
fn from_within(value: &Dynamic, depth: usize, left: &mut usize) -> Result<Value, String> {
    let below = depth
        .checked_sub(1)
        .ok_or_else(|| format!("a command takes no value nested deeper than {DEPTH_MAX}"))?;
    if let Some(values) = value.read_lock::<rhai::Array>() {
        return list_within(&values, below, left);
    }
    if let Some(fields) = value.read_lock::<Map>() {
        return map_within(&fields, below, left);
    }
    let value = value.flatten_clone();
    match plain(&value).or_else(|| app_type(&value)) {
        Some(Value::Float(number)) => finite(number).map(Value::Float),
        Some(Value::Text(text)) => take(left, text.len()).map(|()| Value::Text(text)),
        Some(Value::Bytes(bytes)) => take(left, bytes.len()).map(|()| Value::Bytes(bytes)),
        Some(Value::Quantity(quantity)) => take(left, size_of_val(&*quantity)).map(|()| Value::Quantity(quantity)),
        Some(other) => Ok(other),
        None => Err(format!("a command takes no {}", value.type_name())),
    }
}

/// `values`, each as [from_within].
fn list_within(values: &[Dynamic], depth: usize, left: &mut usize) -> Result<Value, String> {
    // counted before it is allocated, and allocated at once: a list that grows takes up to twice its size
    take(left, values.len().saturating_mul(PART))?;
    let mut list = Vec::with_capacity(values.len());
    for value in values {
        list.push(from_within(value, depth, left)?);
    }
    Ok(Value::List(list))
}

/// `fields`, the value of each as [from_within].
fn map_within(fields: &Map, depth: usize, left: &mut usize) -> Result<Value, String> {
    take(left, fields.len().saturating_mul(FIELD))?;
    let mut map = Vec::with_capacity(fields.len());
    for (name, value) in fields {
        take(left, name.len())?;
        map.push((name.to_string(), from_within(value, depth, left)?));
    }
    Ok(Value::Map(map))
}

/// Takes `size` bytes from what is `left`.
fn take(left: &mut usize, size: usize) -> Result<(), String> {
    *left = left
        .checked_sub(size)
        .ok_or_else(|| format!("a command takes no value of more than {SIZE_BYTES_MAX} bytes in memory"))?;
    Ok(())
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
    let quantity = value.read_lock::<DynQuantity>().map(|quantity| Value::quantity(quantity.clone()));
    quantity.or_else(|| value.read_lock::<SessionTime>().map(|at| Value::Time(*at)))
}

/// How long `quantity` is; a longer time than the session's clock holds is its longest.
pub fn span(quantity: &DynQuantity) -> Result<SessionSpan, String> {
    let length = length(quantity)?;
    let is_back = length.to_f64().is_some_and(|seconds| seconds < 0.0);
    let longest = if is_back { -i64::MAX } else { i64::MAX };
    let nanos = length.at(NANO).and_then(|nanos| i64::try_from(nanos).ok());
    Ok(SessionSpan::new(nanos.unwrap_or(longest)))
}

/// The seconds of `quantity`, whole in nanoseconds, also of one longer than the session's clock holds.
fn length(quantity: &DynQuantity) -> Result<Decimal, String> {
    let second = parse_quantity("1 s", None)?.unit;
    let exact = same_quantity(&quantity.unit, &second).then(|| in_unit(quantity, &second)).flatten();
    if let Some(whole) = exact.filter(|number| number.at(NANO).is_some()) {
        return Ok(whole);
    }
    // a part of a nanosecond
    let seconds = match exact.and_then(Decimal::to_f64) {
        Some(seconds) => seconds,
        None => quantity.convert(&second)?.to_f64(),
    };
    let time = Duration::try_from_secs_f64(seconds.abs()).map_err(|error| format!("{quantity} is no time to use: {error}"))?;
    // at most the seconds of a u64, so it fits
    let long = i128::try_from(time.as_nanos()).unwrap_or(i128::MAX);
    let digits = whole_number(if seconds < 0.0 { -long } else { long });
    Decimal::of(&DynQuantity::new(Prefix::Nano, digits, second)).ok_or_else(|| format!("{quantity} is no time to use"))
}

/// `span` as a quantity in seconds.
fn seconds(span: SessionSpan) -> Result<DynQuantity, String> {
    let second = parse_quantity("1 s", None)?.unit;
    Ok(DynQuantity::new(Prefix::Nano, whole_number(span.get().into()), second))
}

/// The quantity `text` writes.
pub fn quantity(text: &str) -> Result<DynQuantity, String> {
    if text.len() > TEXT_MAX {
        return Err(format!("a quantity is a number and its unit, such as `3.3 V`, not a text of {} bytes", text.len()));
    }
    let text = text.trim();
    // a keyboard has no Ω
    let quantity = match text.strip_suffix("ohm") {
        Some(number) => parse_quantity(&format!("{number}Ω"), None)?,
        None => parse_quantity(text, None)?,
    };
    finite(quantity.to_f64()).map_err(|why| format!("`{text}`: {why}"))?;
    Ok(quantity)
}

/// The number of `quantity` in `unit`, such as `mV`.
pub fn number_in(quantity: &DynQuantity, unit: &str) -> Result<FLOAT, String> {
    // a point of a scale, such as a temperature in °C, has its number in its own unit only
    if quantity.symbol() == unit {
        return number_of(quantity);
    }
    let one = self::quantity(&format!("1 {unit}"))?;
    match product(quantity, &one, true)? {
        Worked::Number(number) if same_quantity(&quantity.unit, &one.unit) => Ok(number),
        _ => Err(format!(
            "{} is {}, `{unit}` is the unit of {}",
            written(quantity),
            kind_of(&quantity.unit),
            kind_of(&one.unit)
        )),
    }
}

/// `a` against `b`; an error for two dimensions.
fn compared(a: &DynQuantity, b: &DynQuantity) -> Result<Ordering, String> {
    let difference = sum(a, b, true)?.to_f64();
    difference.partial_cmp(&0.0).ok_or_else(|| format!("{a} and {b} do not compare"))
}

/// `at` moved by `by`, or back by it.
fn moved(at: SessionTime, by: &DynQuantity, is_back: bool) -> Result<SessionTime, String> {
    // not the span: that ends at the clock's longest, and the time would move by less
    let (from, by) = (Decimal::of(&seconds(at.get())?), length(by)?);
    let by = if is_back { by.negated() } else { Some(by) };
    let moved = from.zip(by).and_then(|(from, by)| from.plus(by)?.at(NANO));
    let nanos = moved
        .and_then(|nanos| i64::try_from(nanos).ok())
        .ok_or_else(|| format!("{} moved that far is past what the session's clock holds", time_text(at)))?;
    Ok(SessionTime::new(SessionSpan::new(nanos)))
}

fn between(a: SessionTime, b: SessionTime) -> Result<DynQuantity, String> {
    let nanos = a.raw().checked_sub(b.raw()).ok_or_else(|| "the two times are too far apart".to_owned())?;
    seconds(SessionSpan::new(nanos))
}

fn at_call<T>(result: Result<T, String>) -> Result<T, Failed> {
    result.map_err(|why| fail(why, Position::NONE))
}

fn worked(result: Result<Worked, String>) -> Result<Dynamic, Failed> {
    at_call(result.map(|worked| match worked {
        Worked::Number(number) => number.into(),
        Worked::Quantity(quantity) => Dynamic::from(quantity),
    }))
}

/// Gives `engine` the quantities, the times and the arithmetic of floats.
pub fn register(engine: &mut Engine) {
    floats(engine);
    quantities(engine);
    products(engine);
    times(engine);
    // the language's own `sleep` blocks the thread where no stop reaches it
    engine.register_fn("sleep", |_: INT| at_call::<()>(Err("sleep takes a time: sleep(q(\"1 s\"))".to_owned())));
    engine.register_fn("sleep", |_: FLOAT| at_call::<()>(Err("sleep takes a time: sleep(q(\"1 s\"))".to_owned())));
}

/// Ends the script where a float is no number any more: the language's own arithmetic goes on with infinity and NaN.
fn floats(engine: &mut Engine) {
    // with them on, the engine computes floats itself and never asks the functions below
    engine.set_fast_operators(false);
    for (name, assigned, work) in FLOATS {
        engine.register_fn(name, move |a: FLOAT, b: FLOAT| at_call(finite(work(a, b))));
        engine.register_fn(name, move |a: FLOAT, b: INT| at_call(finite(work(a, b as FLOAT))));
        engine.register_fn(name, move |a: INT, b: FLOAT| at_call(finite(work(a as FLOAT, b))));
        engine.register_fn(assigned, move |a: &mut FLOAT, b: FLOAT| at_call(finite(work(*a, b)).map(|number| *a = number)));
        engine.register_fn(assigned, move |a: &mut FLOAT, b: INT| {
            at_call(finite(work(*a, b as FLOAT)).map(|number| *a = number))
        });
    }
    for (name, work) in FUNCTIONS {
        engine.register_fn(name, move |number: FLOAT| at_call(finite(work(number))));
    }
    engine.register_fn("log", |number: FLOAT, base: FLOAT| at_call(finite(number.log(base))));
    engine.register_fn("hypot", |a: FLOAT, b: FLOAT| at_call(finite(a.hypot(b))));
    engine.register_fn("parse_float", |text: ImmutableString| {
        let number = text.trim().parse::<FLOAT>().map_err(|error| format!("the text is no number: {error}"));
        at_call(number.and_then(finite))
    });
}

fn quantities(engine: &mut Engine) {
    type Q = DynQuantity;
    engine.register_type_with_name::<Q>("quantity");
    engine.register_fn("q", |text: ImmutableString| at_call(quantity(&text)));
    // a script need not know whether an answer is a text or a quantity already
    engine.register_fn("q", |quantity: Q| quantity);
    engine.register_fn("to_string", |quantity: &mut Q| written(quantity));
    engine.register_fn("to_debug", |quantity: &mut Q| written(quantity));
    engine.register_get("number", |quantity: &mut Q| at_call(number_of(quantity)));
    for name in ["float", "to_float"] {
        engine.register_fn(name, |_: Q| {
            at_call::<FLOAT>(Err("a quantity is no float: use q.number, or q.value(\"mV\") for another unit".to_owned()))
        });
    }
    engine.register_fn("value", |quantity: &mut Q, unit: ImmutableString| at_call(number_in(quantity, &unit)));
    engine.register_fn("unit", |quantity: &mut Q| quantity.symbol());
    engine.register_fn("+", |a: Q, b: Q| at_call(sum(&a, &b, false)));
    engine.register_fn("-", |a: Q, b: Q| at_call(sum(&a, &b, true)));
    engine.register_fn("-", |a: Q| at_call(scaled(&a, &whole_number(-1), false)));
    engine.register_fn("<", |a: Q, b: Q| at_call(compared(&a, &b).map(Ordering::is_lt)));
    engine.register_fn("<=", |a: Q, b: Q| at_call(compared(&a, &b).map(Ordering::is_le)));
    engine.register_fn(">", |a: Q, b: Q| at_call(compared(&a, &b).map(Ordering::is_gt)));
    engine.register_fn(">=", |a: Q, b: Q| at_call(compared(&a, &b).map(Ordering::is_ge)));
    engine.register_fn("==", |a: Q, b: Q| at_call(compared(&a, &b).map(Ordering::is_eq)));
    engine.register_fn("!=", |a: Q, b: Q| at_call(compared(&a, &b).map(Ordering::is_ne)));
}

/// `number` with all its digits: a float holds 53 bits of it.
fn whole(number: INT) -> NumericValue {
    whole_number(number.into())
}

fn products(engine: &mut Engine) {
    type Q = DynQuantity;
    engine.register_fn("*", |a: Q, b: Q| worked(product(&a, &b, false)));
    engine.register_fn("/", |a: Q, b: Q| worked(product(&a, &b, true)));
    engine.register_fn("*", |a: Q, b: FLOAT| at_call(scaled(&a, &NumericValue::F64(b), false)));
    engine.register_fn("*", |a: Q, b: INT| at_call(scaled(&a, &whole(b), false)));
    engine.register_fn("*", |a: FLOAT, b: Q| at_call(scaled(&b, &NumericValue::F64(a), false)));
    engine.register_fn("*", |a: INT, b: Q| at_call(scaled(&b, &whole(a), false)));
    engine.register_fn("/", |a: Q, b: FLOAT| at_call(scaled(&a, &NumericValue::F64(b), true)));
    engine.register_fn("/", |a: Q, b: INT| at_call(scaled(&a, &whole(b), true)));
    engine.register_fn("/", |a: FLOAT, b: Q| worked(inverse(NumericValue::F64(a), &b)));
    engine.register_fn("/", |a: INT, b: Q| worked(inverse(whole(a), &b)));
}

fn times(engine: &mut Engine) {
    type Q = DynQuantity;
    type T = SessionTime;
    engine.register_type_with_name::<T>("time");
    engine.register_fn("to_string", |at: &mut T| time_text(*at));
    engine.register_fn("to_debug", |at: &mut T| time_text(*at));
    engine.register_fn("+", |at: T, by: Q| at_call(moved(at, &by, false)));
    engine.register_fn("+", |by: Q, at: T| at_call(moved(at, &by, false)));
    engine.register_fn("-", |at: T, by: Q| at_call(moved(at, &by, true)));
    engine.register_fn("-", |a: T, b: T| at_call(between(a, b)));
    engine.register_fn("+", |_: T, _: T| {
        at_call::<T>(Err("two times do not add: add a duration, such as `now() + q(\"1 s\")`".to_owned()))
    });
    engine.register_fn("<", |a: T, b: T| a.raw() < b.raw());
    engine.register_fn("<=", |a: T, b: T| a.raw() <= b.raw());
    engine.register_fn(">", |a: T, b: T| a.raw() > b.raw());
    engine.register_fn(">=", |a: T, b: T| a.raw() >= b.raw());
    engine.register_fn("==", |a: T, b: T| a.raw() == b.raw());
    engine.register_fn("!=", |a: T, b: T| a.raw() != b.raw());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_value_is_copied_at_every_level() {
        let shared = Dynamic::from(7_i64).into_shared();
        let inner = Dynamic::from_array(vec![shared.clone(), Dynamic::from(quantity("5 V").expect("5 V"))]);
        let outer = Dynamic::from_array(vec![inner.into_shared(), shared]).into_shared();
        let five = Value::quantity(quantity("5 V").expect("5 V"));
        let expected = Value::List(vec![Value::List(vec![Value::Integer(7), five]), Value::Integer(7)]);
        assert_eq!(from_script(&outer), Ok(expected), "no level stays shared");
    }

    #[test]
    fn a_value_nested_too_deep_is_refused() {
        let nested = |levels: usize| (1..levels).fold(Dynamic::UNIT, |inner, _| Dynamic::from_array(vec![inner]));
        from_script(&nested(DEPTH_MAX)).expect("the deepest that goes");
        let error = from_script(&nested(DEPTH_MAX + 1)).expect_err("one too deep");
        assert!(error.contains("nested deeper"), "{error}");
    }

    #[test]
    fn shared_lists_that_double_at_each_level_end_with_an_error() {
        let double = |inner: Dynamic, _| {
            let inner = inner.into_shared();
            Dynamic::from_array(vec![inner.clone(), inner])
        };
        let error = from_script(&(2..DEPTH_MAX).fold(Dynamic::UNIT, double)).expect_err("2^30 values");
        assert!(error.contains("bytes in memory"), "{error}");
    }

    #[test]
    fn a_long_list_counts_the_bytes_of_its_parts() {
        let list = |parts| Dynamic::from_array(vec![Dynamic::UNIT; parts]);
        let parts_max = SIZE_BYTES_MAX / PART;
        from_script(&list(parts_max)).expect("the longest that goes");
        let error = from_script(&list(parts_max + 1)).expect_err("one part too many");
        assert!(error.contains("bytes in memory"), "{error}");
    }

    #[test]
    fn a_float_that_is_no_number_does_not_go_out() {
        for number in [FLOAT::NAN, FLOAT::INFINITY, FLOAT::NEG_INFINITY] {
            from_script(&Dynamic::from_array(vec![number.into()])).expect_err("no number");
        }
    }

    #[test]
    fn a_length_of_time_is_exact_and_ends_at_the_clocks_longest() {
        let span = |text: &str| span(&quantity(text).expect(text)).map(SessionSpan::get);
        assert_eq!(span("9007199254740993 ns"), Ok(9_007_199_254_740_993), "past a float's digits");
        assert_eq!(span("0.1 s"), Ok(100_000_000));
        assert_eq!(span("99999999999999999999 s"), Ok(i64::MAX));
        assert_eq!(span("-99999999999999999999 s"), Ok(-i64::MAX));
        span("5 V").expect_err("a voltage is no time");
    }
}
