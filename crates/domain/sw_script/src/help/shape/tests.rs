//! How the types of a schema are told and written.

use super::*;
use serde_json::json;

fn example(doc: &Json) -> String {
    written(&Shape::of(doc).example())
}

#[test]
fn a_quantity_has_its_unit_and_stays_in_its_range() {
    let volts = json!({ "type": "string", "x-unit": "V", "x-min": "0 V", "x-max": "5 V" });
    assert_eq!(example(&volts), r#"q("1 V")"#);
    assert_eq!(Shape::of(&volts).words(), "a quantity in V, from 0 V to 5 V");
    let high = json!({ "type": "string", "x-unit": "mV", "x-min": "3300 mV" });
    assert_eq!(example(&high), r#"q("3300 mV")"#, "1 mV is below the range");
    let rows = json!({ "type": "string", "x-unit": "row" });
    assert_eq!(example(&rows), r#"q("1 row")"#, "a counted thing is a unit too");
    let own = json!({ "type": "string", "x-unit": "widget" });
    assert_eq!(example(&own), "1", "no unit `q` knows");
}

#[test]
fn a_key_is_quoted_when_it_is_no_plain_word() {
    for plain in ["level", "max_voltage", "shared_bus", "a1"] {
        assert_eq!(key(plain), plain);
    }
    for name in ["shared", "print", "_", "1st", "a b", ""] {
        assert_eq!(key(name), format!("\"{name}\""));
    }
}

#[test]
fn a_choice_is_written_as_a_text_or_as_a_map() {
    let doc = json!({
        "$ref": "#/$defs/Mode",
        "$defs": {
            "Mode": { "oneOf": [
                { "const": "ForceOff" },
                { "type": "object", "properties": { "ForceOn": { "$ref": "#/$defs/On" } }, "required": ["ForceOn"] },
                { "type": "string", "pattern": "^<unknown [0-9]+>$" },
            ] },
            "On": { "type": "object", "required": ["max_voltage"], "properties": {
                "max_voltage": { "type": "string", "x-unit": "V" },
                "note": { "anyOf": [{ "type": "null" }, { "type": "string" }] },
            } },
        },
    });
    let mode = Shape::of(&doc);
    assert_eq!(mode.words(), r#"one of "ForceOff", #{ ForceOn: … }"#);
    assert_eq!(written(&mode.example()), r#""ForceOff""#);
    let on = mode.member("ForceOn").expect("a variant with fields");
    assert_eq!(written(&on.example()), r#"#{ max_voltage: q("1 V") }"#, "only what must be there");
    assert!(on.member("note").expect("a field").may_be_none, "an Option");
}

#[test]
fn a_type_within_itself_ends() {
    let doc = json!({ "$ref": "#/$defs/Tree", "$defs": {
        "Tree": { "type": "object", "required": ["below"], "properties": {
            "below": { "type": "array", "items": { "$ref": "#/$defs/Tree" } },
        } },
        "Loop": { "$ref": "#/$defs/Loop" },
    } });
    assert!(example(&doc).starts_with("#{ below: [#{ below: "), "some levels of it");
    let endless = json!({ "$ref": "#/$defs/Loop", "$defs": { "Loop": { "$ref": "#/$defs/Loop" } } });
    assert_eq!(Shape::of(&endless).kind(), Kind::Other, "a link to itself is no type");
}

#[test]
fn a_length_from_a_device_is_bounded() {
    let doc = json!({ "type": "array", "minItems": u64::MAX, "items": { "type": "integer", "minimum": 3, "maximum": 9 } });
    let Value::List(elements) = Shape::of(&doc).example() else {
        panic!("a list")
    };
    assert_eq!(elements.len(), usize::from(WRITTEN_ITEMS_MAX.get()));
    assert_eq!(elements[0], Value::Integer(3), "1 is below the range");
}

#[test]
fn a_key_rhai_keeps_for_itself_is_quoted() {
    assert_eq!([key("name"), key("default"), key("a b")], ["name", r#""default""#, r#""a b""#]);
}

/// How many values `value` is made of.
fn count(value: &Value) -> usize {
    1 + match value {
        Value::List(values) => values.iter().map(count).sum(),
        Value::Map(fields) => fields.iter().map(|(_, value)| count(value)).sum(),
        _ => 0,
    }
}

#[test]
fn lists_of_lists_have_one_limit_together() {
    let nested = |doc: Json| json!({ "type": "array", "minItems": 64, "items": doc });
    // 64 times 64 times 64 numbers without the limit
    let doc = nested(nested(nested(json!({ "type": "integer" }))));
    let example = Shape::of(&doc).example();
    assert!(count(&example) <= WRITTEN_VALUES_MAX, "{} values", count(&example));
    assert!(count(&example) > usize::from(WRITTEN_ITEMS_MAX.get()), "it is no empty list");
}

#[test]
fn a_deeply_nested_value_is_written_whole() {
    let mut doc = json!({ "type": "integer" });
    let mut whole = Value::Integer(1);
    // as deep as the commands nest
    for _level in 0..12 {
        doc = json!({ "type": "array", "minItems": 1, "items": doc });
        whole = Value::List(vec![whole]);
    }
    assert_eq!(Shape::of(&doc).example(), whole);
}
