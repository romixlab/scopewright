//! Numbers as an agent reads them: measured ones with six significant digits, any other with all it has.

use serde_json::{Number, Value};

/// Digits after the first one that a number keeps.
const DIGITS_AFTER_FIRST: usize = 5;

/// The units of a time, as eventfull writes them.
const TIME_UNITS: [&str; 5] = ["s", "ms", "us", "µs", "ns"];

/// The ends of the names of times.
const TIME_NAMES: [&str; 4] = ["_s", "_ms", "_us", "_ns"];

/// Writes each number in `value` that is a 32-bit float with the fewest digits that read back as it: 0.1, not
/// 0.10000000149011612. Any other stays exact.
pub fn unwidened(value: &mut Value) {
    match value {
        Value::Number(number) => {
            if let Some(plain) = narrow(number) {
                *number = plain;
            }
        }
        Value::Array(all) => all.iter_mut().for_each(unwidened),
        Value::Object(fields) => fields.values_mut().for_each(unwidened),
        _ => {}
    }
}

/// `number` as the 32-bit float it is; `None` for a whole one and for one that is none.
fn narrow(number: &Number) -> Option<Number> {
    let exact = number.as_f64().filter(|exact| number.is_f64() && exact.fract() != 0.0)?;
    let narrow = exact as f32;
    if f64::from(narrow) != exact {
        return None;
    }
    narrow.to_string().parse().ok().and_then(Number::from_f64)
}

/// Rounds the numbers in `value` to six significant digits. Whole numbers stay as they are, and so do times: what is named
/// as one, `period_s`, and what stands in an object whose `unit` is one of time.
pub fn rounded(value: &mut Value) {
    round(value, false);
}

fn round(value: &mut Value, is_time: bool) {
    match value {
        Value::Number(number) if !is_time => {
            if let Some(short) = short(number) {
                *number = short;
            }
        }
        Value::Array(all) => all.iter_mut().for_each(|value| round(value, is_time)),
        Value::Object(fields) => {
            let is_time = match fields.get("unit") {
                Some(Value::String(unit)) => TIME_UNITS.contains(&unit.as_str()),
                _ => is_time,
            };
            for (name, value) in fields.iter_mut() {
                round(value, is_time || TIME_NAMES.iter().any(|end| name.ends_with(end)));
            }
        }
        _ => {}
    }
}

/// `number` with six digits; `None` for a whole one.
fn short(number: &Number) -> Option<Number> {
    let exact = number.as_f64().filter(|_| number.is_f64())?;
    if exact.fract() == 0.0 {
        return None;
    }
    let text = format!("{exact:.DIGITS_AFTER_FIRST$e}");
    text.parse().ok().and_then(Number::from_f64)
}

#[cfg(test)]
mod tests {
    use super::{rounded, unwidened};
    use serde_json::{Value, json};

    fn of(mut value: Value) -> Value {
        rounded(&mut value);
        value
    }

    #[test]
    fn a_number_keeps_six_digits() {
        assert_eq!(
            of(json!([0.123_456_789, -1_234.567_89, 1.234_567_89e-9])),
            json!([0.123_457, -1234.57, 1.234_57e-9])
        );
        assert_eq!(of(json!(0.1)), json!(0.1));
    }

    #[test]
    fn a_32_bit_float_loses_only_the_digits_it_never_had() {
        let mut value = json!({ "level": f64::from(0.1_f32), "small": f64::from(1.234_567_9e-9_f32), "frequency": 433.920_125_4 });
        unwidened(&mut value);
        assert_eq!(value, json!({ "level": 0.1, "small": 1.234_567_9e-9, "frequency": 433.920_125_4 }));
    }

    #[test]
    fn a_whole_number_stays() {
        let whole = json!([123_456_789_012_i64, u64::MAX, 48_000_001.0, 0.0]);
        assert_eq!(of(whole.clone()), whole);
    }

    #[test]
    fn a_time_stays() {
        let times = json!({
            "period_s": 0.001_234_567_89,
            "fields": [{ "name": "(interval)", "unit": "s", "mean": 0.123_456_789, "rows": [[12.345_678_9]] }],
        });
        assert_eq!(of(times.clone()), times);
        let level = json!({ "unit": "V", "mean": 0.123_456_789 });
        assert_eq!(of(level)["mean"], json!(0.123_457));
    }
}
