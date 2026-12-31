//! Messages in JSON. Their schema is not needed: the names and kinds of the values are in the text.

use super::{Fault, Leaf, Walk, is_long};
use serde_json::{Map, Number, Value};
use ww_si::Count;

pub(super) fn decode(data: &[u8], walk: &mut Walk<'_>) -> Result<(), Fault> {
    // the cause names a place in one of many messages, which tells a person nothing
    let Ok(message) = serde_json::from_slice(data) else {
        return Err("it is no JSON");
    };
    value(&message, walk)
}

fn value(value: &Value, walk: &mut Walk<'_>) -> Result<(), Fault> {
    walk.spend()?;
    match value {
        // no value is told, so none is left out
        Value::Null => {}
        Value::Bool(flag) => walk.leaf(Leaf::Flag(*flag)),
        Value::Number(value) => walk.leaf(number(value)),
        Value::String(text) => walk.leaf(Leaf::Text(text)),
        Value::Array(values) => return list(values, walk),
        Value::Object(fields) if is_moment(fields) => walk.leaf(Leaf::Moment),
        Value::Object(fields) => {
            for (name, field) in fields {
                walk.at(name, |walk| walk.deeper(|walk| self::value(field, walk)))?;
            }
        }
    }
    Ok(())
}

fn number(number: &Number) -> Leaf<'static> {
    let whole = number.as_i64().map(i128::from).or_else(|| number.as_u64().map(i128::from));
    whole.map_or_else(|| Leaf::Number(number.as_f64().unwrap_or(f64::NAN)), Leaf::Whole)
}

/// Tells the `values` of a list.
fn list(values: &[Value], walk: &mut Walk<'_>) -> Result<(), Fault> {
    let length = Count::new(values.len() as u64);
    if is_long(length) {
        walk.long(length);
        return Ok(());
    }
    for (index, element) in values.iter().enumerate() {
        walk.at_index(index, |walk| walk.deeper(|walk| value(element, walk)))?;
    }
    Ok(())
}

/// Whether `fields` are a time as Foxglove's schemas and ROS write it.
fn is_moment(fields: &Map<String, Value>) -> bool {
    let has = |name: &str| fields.get(name).is_some_and(Value::is_number);
    fields.len() == 2 && has("sec") && (has("nsec") || has("nanosec"))
}

#[cfg(test)]
mod tests {
    use crate::decode::Decoder;
    use crate::decode::seen::seen;

    #[test]
    fn values_have_the_path_of_their_names() {
        let text = br#"{"stamp": {"sec": 1, "nsec": 2}, "pose": {"x": 1.5, "on": true}, "list": [1, "a"], "none": null}"#;
        let (values, is_whole) = seen(&Decoder::Json, text);
        assert!(is_whole);
        let expected = [
            "stamp Moment",
            "pose.x Number(1.5)",
            "pose.on Flag(true)",
            "list[0] Whole(1)",
            "list[1] Text(\"a\")",
        ];
        assert_eq!(values, expected);
    }

    #[test]
    fn a_long_list_is_told_by_its_length() {
        let list = format!("{:?}", [0; 17]);
        assert_eq!(seen(&Decoder::Json, list.as_bytes()).0, [" has 17"]);
        assert!(!seen(&Decoder::Json, b"{\"a\": ").1, "it is cut");
        let deep = "[".repeat(40) + &"]".repeat(40);
        assert!(!seen(&Decoder::Json, deep.as_bytes()).1, "it lies too deep");
    }
}
