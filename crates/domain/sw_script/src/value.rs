//! The values that pass between a script and the app, in no language's own types.

use serde_json::{Map, Number, Value as Json};
use sw_api_types::SessionTime;
use ww_quantity::DynQuantity;

/// Deepest nesting of a value; what lies deeper in one from the app is cut to [Value::Unit].
pub const DEPTH_MAX: usize = 32;

/// A value a script gives to a command or gets from one.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Nothing.
    Unit,
    /// Yes or no.
    Flag(bool),
    /// A whole number.
    Integer(i64),
    /// A number.
    Float(f64),
    /// A text.
    Text(String),
    /// Bytes.
    Bytes(Vec<u8>),
    /// Values in order.
    List(Vec<Value>),
    /// Values by name, in the order of the type.
    Map(Vec<(String, Value)>),
    /// A number with its unit; apart, so that the other values and a list of them stay small.
    Quantity(Box<DynQuantity>),
    /// A point on the session's timeline.
    Time(SessionTime),
}

/// Most bytes a value takes beside what it holds: a script gives lists of 100,000 of them.
const VALUE_BYTES_MAX: usize = 32;
const _: () = assert!(size_of::<Value>() <= VALUE_BYTES_MAX, "a list of numbers stays small");

impl Value {
    /// `quantity` as a value.
    #[must_use]
    pub fn quantity(quantity: DynQuantity) -> Self {
        Self::Quantity(Box::new(quantity))
    }

    /// The value as the JSON the API's codec reads: a quantity as its text
    /// ([crate::decimal::sent]), a time as its nanoseconds.
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::Unit => Json::Null,
            Self::Flag(flag) => Json::Bool(*flag),
            Self::Integer(value) => Json::from(*value),
            // JSON holds no NaN and no infinity: the codec reads their names, and null would be "not given"
            Self::Float(value) => Number::from_f64(*value).map_or_else(|| Json::from(value.to_string()), Json::Number),
            Self::Text(text) => Json::from(text.as_str()),
            Self::Bytes(bytes) => bytes.iter().copied().map(Json::from).collect(),
            Self::List(values) => values.iter().map(Self::to_json).collect(),
            Self::Map(fields) => {
                let fields: Map<String, Json> = fields.iter().map(|(name, value)| (name.clone(), value.to_json())).collect();
                Json::Object(fields)
            }
            Self::Quantity(quantity) => Json::from(crate::decimal::sent(quantity)),
            Self::Time(at) => Json::from(sent_time(*at)),
        }
    }

    /// The value `json` holds.
    #[must_use]
    pub fn from_json(json: Json) -> Self {
        Self::within(json, DEPTH_MAX)
    }

    fn within(json: Json, depth: usize) -> Self {
        let Some(below) = depth.checked_sub(1) else { return Self::Unit };
        match json {
            Json::Null => Self::Unit,
            Json::Bool(flag) => Self::Flag(flag),
            Json::Number(number) => number.as_i64().map_or_else(|| Self::Float(number.as_f64().unwrap_or(f64::NAN)), Self::Integer),
            Json::String(text) => Self::Text(text),
            Json::Array(values) => Self::List(values.into_iter().map(|value| Self::within(value, below)).collect()),
            Json::Object(fields) => Self::Map(fields.into_iter().map(|(name, value)| (name, Self::within(value, below))).collect()),
        }
    }
}

/// The nanoseconds of a second.
const SECOND: u64 = 1_000_000_000;

/// `at` as the timeline shows it: seconds from the session's start, exact.
#[must_use]
pub fn time_text(at: SessionTime) -> String {
    format!("{} s", seconds(at))
}

fn seconds(at: SessionTime) -> String {
    let nanos = at.raw().unsigned_abs();
    let sign = if at.raw() < 0 { "-" } else { "" };
    let part = format!("{:09}", nanos % SECOND);
    let part = part.trim_end_matches('0');
    let point = if part.is_empty() { "" } else { "." };
    format!("{sign}{}{point}{part}", nanos / SECOND)
}

/// `at` as text for a command.
///
/// The codec reads a fraction as a float, which does not hold each nanosecond of a time past 97 days. Such a time goes
/// out in ns, which the codec refuses: a time is never sent as another one.
// TODO(SCR-1): ns alone, once ww_quantity's `parse_point_in` reads a prefix before the `s` of a point
fn sent_time(at: SessionTime) -> String {
    let text = seconds(at);
    let is_exact = !text.contains('.') || text.parse::<f64>().is_ok_and(|value| value.to_string() == text);
    if is_exact { time_text(at) } else { format!("{} ns", at.raw()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::SessionSpan;
    use ww_quantity::parse_quantity;

    #[test]
    fn a_quantity_goes_out_as_its_text() {
        let volts = parse_quantity("3.3 V", None).expect("a quantity");
        let value = Value::Map(vec![("level".to_owned(), Value::quantity(volts))]);
        assert_eq!(value.to_json(), serde_json::json!({ "level": "3300 mV" }));
    }

    #[test]
    fn a_time_goes_out_in_seconds_to_the_nanosecond_or_not_at_all() {
        let sent = |nanos: i64| sent_time(SessionTime::new(SessionSpan::new(nanos)));
        assert_eq!(sent(1_500_000_001), "1.500000001 s");
        assert_eq!(sent(-20), "-0.00000002 s");
        assert_eq!(sent(0), "0 s");
        assert_eq!(sent(4_000_000_123_456_789), "4000000.123456789 s", "46 days");
        assert_eq!(sent(9_000_000_000_000_000_000), "9000000000 s", "whole seconds have no limit");
        assert_eq!(sent(i64::MAX), "9223372036854775807 ns", "no float holds it");
    }

    #[test]
    fn a_number_json_does_not_hold_is_not_left_out() {
        assert_eq!(Value::Float(f64::NAN).to_json(), Json::from("NaN"), "null would read as an argument not given");
        assert_eq!(Value::Float(f64::INFINITY).to_json(), Json::from("inf"));
    }

    #[test]
    fn a_value_nested_too_deep_is_cut() {
        let mut json = Json::from(1);
        for _ in 0..100 {
            json = Json::Array(vec![json]);
        }
        let mut value = Value::from_json(json);
        let mut depth = 0;
        while let Value::List(mut inner) = value {
            value = inner.pop().expect("one value");
            depth += 1;
        }
        assert_eq!((depth, value), (DEPTH_MAX, Value::Unit));
    }
}
