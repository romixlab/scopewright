//! The items of scripts, told as text (SCR-1): the timeline, the table and the search show them without the script.

use std::sync::Arc;
use sw_describe::{DECIMALS, Describe, Description, FieldValue as Told, Holds, ItemKind, Tone};
use sw_items::ITEMS_CRATE;
use sw_items::i2c::bytes_text;
use sw_items::script::{FieldValueOwned, SCRIPT_ITEM_PATH, ScriptItemOwned, Verdict};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;

/// Class of an item whose script checked nothing.
pub const UNCHECKED: u8 = 0;
/// Class of an item that is as it should be.
pub const OK: u8 = 1;
/// Class of an item that is not.
pub const BAD: u8 = 2;

/// The row that says what the script's check found.
const CHECK: &str = "check";
/// The row with the item's bytes, in hex.
const BYTES: &str = "bytes";

/// The class of an item with `verdict`.
fn class_of(verdict: &Verdict) -> u8 {
    match verdict {
        Verdict::Unchecked | Verdict::Unknown(_) => UNCHECKED,
        Verdict::Ok => OK,
        Verdict::Bad => BAD,
    }
}

/// What the row [CHECK] of an item of `class` says; `None` for one whose script checked nothing.
fn check(class: u8) -> Option<(&'static str, Tone)> {
    match class {
        OK => Some(("good", Tone::Plain)),
        BAD => Some(("bad", Tone::Error)),
        _ => None,
    }
}

/// `value` as a description holds it.
fn told_value(value: &FieldValueOwned) -> Told {
    match value {
        FieldValueOwned::Flag(flag) => Told::Flag(*flag),
        FieldValueOwned::Integer { value, unit } => Told::Integer { value: *value, unit: unit.to_string().into() },
        FieldValueOwned::Number { value, unit } => Told::Number { value: *value, unit: unit.to_string().into() },
        FieldValueOwned::Text(text) => Told::Text(text.to_string()),
        // of a newer app: named, without a value this one could read
        FieldValueOwned::Unknown(_) => Told::Text("?".to_owned()),
    }
}

/// Tells a [ScriptItemOwned].
#[derive(Clone, Copy, Debug, Default)]
pub struct ScriptItemDescriber;

inventory::submit!(sw_describe::Linked { make: || Arc::new(ScriptItemDescriber) });

impl Describe for ScriptItemDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: SCRIPT_ITEM_PATH }
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "items of a script",
            hover: "What a decoder or an analysis written as a script wrote: a title and named values.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let item = ScriptItemOwned::from_ww_bytes_owned(payload).ok()?;
        let class = class_of(&item.verdict);
        let title = item.title.to_string();
        let line = if class == BAD { format!("{title}, bad") } else { title.clone() };
        let mut told = Description::new(line, title, class);
        if let Some((text, tone)) = check(class) {
            told.row(CHECK, text.to_owned()).outcome(tone);
            told.text(CHECK, text.to_owned());
        }
        for field in item.values.iter() {
            told.measured(field.name.to_string(), told_value(&field.value), DECIMALS);
        }
        if !item.bytes.is_empty() {
            told.row(BYTES, bytes_text(&item.bytes));
            told.text(BYTES, bytes_text(&item.bytes));
        }
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_describe::Describers;
    use sw_items::script::ScriptFieldOwned;
    use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};

    #[test]
    fn a_bad_item_says_so_and_shows_its_values() {
        let field = |name: &str, value| ScriptFieldOwned { name: MaxLen::new(name.to_owned()).expect("short"), value };
        let item = ScriptItemOwned {
            title: MaxLen::new("GPGGA".to_owned()).expect("short"),
            verdict: Verdict::Bad,
            values: MaxLen::new(vec![
                field("ok", FieldValueOwned::Flag(false)),
                field("fields", FieldValueOwned::Integer { value: 15, unit: MaxLen::new(String::new()).expect("short") }),
            ])
            .expect("few"),
            bytes: MaxLen::new(vec![0x24, 0x0A]).expect("few"),
        };
        let payload = item.to_ww_bytes_owned().expect("it encodes");
        let told = ScriptItemDescriber.describe(&payload, 0, 3).expect("an item");
        assert_eq!((told.line.as_str(), told.class), ("GPGGA, bad", BAD));
        let rows: Vec<_> = told.rows().iter().map(|row| (&*row.name, row.text.as_str())).collect();
        assert_eq!(rows, [("check", "bad"), ("ok", "no"), ("fields", "15"), ("bytes", "24 0A")]);
    }

    #[test]
    fn an_item_without_a_check_says_nothing_of_one() {
        let item = ScriptItemOwned {
            title: MaxLen::new("boot".to_owned()).expect("short"),
            verdict: Verdict::Unchecked,
            values: MaxLen::new(Vec::new()).expect("none"),
            bytes: MaxLen::new(Vec::new()).expect("none"),
        };
        let payload = item.to_ww_bytes_owned().expect("it encodes");
        let told = ScriptItemDescriber.describe(&payload, 0, 3).expect("an item");
        assert_eq!((told.line.as_str(), told.class), ("boot", UNCHECKED));
        assert!(told.rows().is_empty(), "{:?}", told.rows());
    }

    #[test]
    fn the_app_finds_the_describer() {
        let mut all = Describers::default();
        all.register_linked();
        assert!(all.of(ITEMS_CRATE, SCRIPT_ITEM_PATH).is_some());
    }
}
