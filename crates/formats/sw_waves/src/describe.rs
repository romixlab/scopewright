//! The items of a signal as a person and an agent read them. Numbers are told by their type alone, so a timeline draws them
//! as a curve.

use crate::Levels;
use std::sync::Arc;
use sw_describe::{Describe, Description, FieldDef, FieldValue, Holds, ItemKind};
use sw_items::ITEMS_CRATE;
use sw_items::wave::{WAVE_LEVELS_PATH, WAVE_TEXT_PATH, WaveLevelsOwned, WaveTextOwned, WaveTime};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;

/// Class of a value of 0 and 1 alone, and of a text.
const KNOWN: u8 = 0;
/// Class of a value with a bit that is neither.
const UNKNOWN: u8 = 1;
/// Class of a value that nothing drives.
const OPEN: u8 = 2;

inventory::submit!(sw_describe::Linked { make: || Arc::new(LevelsDescriber) });
inventory::submit!(sw_describe::Linked { make: || Arc::new(TextDescriber) });

/// Tells a [WaveLevelsOwned].
#[derive(Clone, Copy, Debug, Default)]
pub struct LevelsDescriber;

impl Describe for LevelsDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: WAVE_LEVELS_PATH }
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "levels of a signal",
            hover: "The value a signal has until it changes: 0, 1, Z for not driven, X for unknown, and L, H, W, U and - of VHDL.",
        })
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        const FIELDS: &[FieldDef] = &[FieldDef::text("value"), FieldDef::text("bits"), FieldDef::integer("number", "")];
        Some(FIELDS)
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let item = WaveLevelsOwned::from_ww_bytes_owned(payload).ok()?;
        // an item of a file may say any width: its planes say how many bits it can have
        if item.width.get() as usize > sw_items::wave::WAVE_PLANE_MAX * 8 {
            return None;
        }
        let planes = [&item.value, &item.other, &item.weak, &item.special];
        let levels = Levels::of_planes(item.width, planes.map(|plane| plane.as_slice()));
        let class = match (levels.is_driven(), levels.is_open()) {
            (true, _) => KNOWN,
            (_, true) => OPEN,
            _ => UNKNOWN,
        };
        let text = levels.text();
        let mut told = Description::new(text.clone(), text.clone(), class);
        let number = levels.number();
        if item.width.get() > 1 {
            told.row("bits", levels.letters());
            if let Some(number) = number {
                told.row("decimal", number.to_string());
            }
        }
        beyond(&mut told, item.time);
        told.text("value", text);
        told.text("bits", levels.letters());
        if let Some(value) = number {
            told.field("number", FieldValue::Integer { value, unit: "".into() });
        }
        Some(told)
    }

    fn about(&self, name: &str) -> Option<&str> {
        let fields = [
            ("value", "The value: the letter of one bit, or all bits in hexadecimal."),
            ("bits", "The level of each bit, the highest first."),
            ("number", "The value as a number, where every bit is 0 or 1."),
        ];
        sw_describe::meaning(&fields, name)
    }
}

/// Tells a [WaveTextOwned].
#[derive(Clone, Copy, Debug, Default)]
pub struct TextDescriber;

impl Describe for TextDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: WAVE_TEXT_PATH }
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "texts of a simulation",
            hover: "The text a signal has until it changes, or the times at which an event of the simulation happened.",
        })
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        const FIELDS: &[FieldDef] = &[FieldDef::text("text")];
        Some(FIELDS)
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let item = WaveTextOwned::from_ww_bytes_owned(payload).ok()?;
        let text = item.text.map_or_else(|| "event".to_owned(), |text| text.into_inner());
        let mut told = Description::new(text.clone(), text.clone(), KNOWN);
        beyond(&mut told, item.time);
        told.text("text", text);
        Some(told)
    }

    fn about(&self, name: &str) -> Option<&str> {
        sw_describe::meaning(&[("text", "The text, or event for one that happened.")], name)
    }
}

/// Adds what the time of an item has beyond the nanosecond that the timeline shows.
fn beyond(told: &mut Description, time: WaveTime) {
    if let WaveTime::After(femtos) = time {
        told.row("starts later by", format!("{} fs", femtos.get()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_items::wave::{WaveFemtos, WaveWidth};
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

    fn told(digits: &str, width: u32) -> Description {
        let (levels, _) = Levels::of(digits.as_bytes(), WaveWidth::new(width)).expect("levels");
        let [value, other, weak, special] = levels.into_planes().map(|plane| MaxLen::new(plane).expect("short"));
        let time = WaveTime::After(WaveFemtos::new(250_000));
        let item = WaveLevelsOwned { width: WaveWidth::new(width), value, other, weak, special, time };
        let bytes = item.to_ww_bytes_owned().expect("it encodes");
        LevelsDescriber.describe(&bytes, 0, 4).expect("it is told")
    }

    #[test]
    fn a_value_is_told_with_its_bits_and_its_exact_time() {
        let byte = told("00101111", 8);
        assert_eq!((byte.line.as_str(), byte.class), ("0x2F", KNOWN));
        let rows: Vec<_> = byte.rows().iter().map(|row| row.text.as_str()).collect();
        assert_eq!(rows, ["00101111", "47", "250000 fs"]);
        assert_eq!((told("z", 1).line, told("z", 4).class), ("Z".to_owned(), OPEN));
        assert_eq!((told("1x", 2).line, told("1x", 2).class), ("0x?".to_owned(), UNKNOWN));
    }

    #[test]
    fn an_event_and_a_text_are_told() {
        let text = |text: Option<&str>| {
            let text = text.map(|text| MaxLen::new(text.to_owned()).expect("short"));
            let bytes = WaveTextOwned { text, time: WaveTime::Whole }.to_ww_bytes_owned().expect("it encodes");
            TextDescriber.describe(&bytes, 0, 4).expect("it is told").line
        };
        assert_eq!((text(None), text(Some("IDLE"))), ("event".to_owned(), "IDLE".to_owned()));
        assert!(TextDescriber.describe(&[], 0, 4).is_none());
    }
}
