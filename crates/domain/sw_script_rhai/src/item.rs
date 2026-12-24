//! The item a decoder or an analysis makes from a title and a map.

use crate::value::from_script;
use rhai::Map;
use sw_items::script::{
    BYTES_MAX, FieldValueOwned, NAME_MAX, ScriptFieldOwned, ScriptItemOwned, TEXT_MAX, TITLE_MAX, UNIT_MAX, VALUES_MAX, Verdict,
};
use sw_script::Value;
use ww_api::prelude::MaxLen;

/// The field that is the verdict, when it is a flag.
const VERDICT: &str = "ok";
/// The field that is the item's bytes, when it holds bytes.
const BYTES: &str = "bytes";

/// The fields that are no values of the item: [VERDICT] and [BYTES].
const BESIDE: usize = 2;

fn too_many() -> String {
    format!("an item has at most {VALUES_MAX} values")
}

fn no_field(name: &str) -> String {
    format!("the value `{name}` of an item is a flag, a number, a quantity or a text")
}

/// `text` cut to `MAX` bytes at a character.
fn cut<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    let end = text.floor_char_boundary(MAX);
    MaxLen::new(text[..end].to_owned()).expect("it is cut to MAX")
}

/// The item called `title` with the fields of `values`: `ok` is its verdict, `bytes` its bytes.
pub fn item(title: &str, values: &Map) -> Result<ScriptItemOwned, String> {
    let mut item = ScriptItemOwned {
        title: cut::<TITLE_MAX>(title),
        verdict: Verdict::Unchecked,
        values: MaxLen::new(Vec::new()).expect("no value is within the most"),
        bytes: MaxLen::new(Vec::new()).expect("no byte is within the most"),
    };
    // told before a value is converted: a script may try again and again
    if values.len() > VALUES_MAX + BESIDE {
        return Err(too_many());
    }
    let mut fields = Vec::new();
    for (name, value) in values {
        if value.is_array() || value.is_map() {
            return Err(no_field(name));
        }
        fields.extend(take(&mut item, name, from_script(value)?)?);
    }
    // its size is counted by its length
    fields.shrink_to_fit();
    item.values = MaxLen::new(fields).ok().ok_or_else(too_many)?;
    Ok(item)
}

/// Takes the `value` called `name` into `item` when it is its verdict or its bytes; any other is one of its fields.
fn take(item: &mut ScriptItemOwned, name: &str, value: Value) -> Result<Option<ScriptFieldOwned>, String> {
    match value {
        Value::Flag(ok) if name == VERDICT => item.verdict = if ok { Verdict::Ok } else { Verdict::Bad },
        Value::Bytes(bytes) if name == BYTES => {
            item.bytes = MaxLen::new(bytes).ok().ok_or_else(|| format!("an item has at most {BYTES_MAX} bytes"))?;
        }
        value => return Ok(Some(ScriptFieldOwned { name: cut::<NAME_MAX>(name), value: field(name, value)? })),
    }
    Ok(None)
}

/// `value` of the field `name` as an item holds it.
fn field(name: &str, value: Value) -> Result<FieldValueOwned, String> {
    let no_unit = || cut::<UNIT_MAX>("");
    Ok(match value {
        Value::Flag(flag) => FieldValueOwned::Flag(flag),
        Value::Integer(value) => FieldValueOwned::Integer { value, unit: no_unit() },
        Value::Float(value) => FieldValueOwned::Number { value, unit: no_unit() },
        Value::Quantity(quantity) => FieldValueOwned::Number {
            value: quantity.to_f64(),
            unit: cut::<UNIT_MAX>(&quantity.symbol()),
        },
        Value::Text(text) => FieldValueOwned::Text(cut::<TEXT_MAX>(&text)),
        Value::Time(at) => FieldValueOwned::Text(cut::<TEXT_MAX>(&format!("{} ns", at.raw()))),
        Value::Unit | Value::Bytes(_) | Value::List(_) | Value::Map(_) => {
            return Err(no_field(name));
        }
    })
}
