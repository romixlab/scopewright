//! Values as a person reads them.

use crate::chip_map::{ChipField, ChipRegister, ChipValue};
use crate::map::{Field, Register, Scale, Value, Width};
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use alloc::{borrow::ToOwned as _, format};

impl Register {
    /// Its value `raw` in words: a number with its unit, `3.700 V`, or the names of the bits that are set, `SCD, CUV`.
    pub fn text(&self, raw: u16) -> String {
        match &self.value {
            Value::Number(scale) => scale.text(self.signed(raw, scale)),
            Value::Bits(fields) => {
                bits_text(fields.iter().filter_map(|field| field.said(raw)).collect(), u32::from(raw & !self.known_bits()))
            }
        }
    }

    /// `raw` as the number it stands for, before its scale.
    fn signed(&self, raw: u16, scale: &Scale) -> i32 {
        let [low, high] = raw.to_le_bytes();
        match (scale.signed, self.width) {
            (false, _) => i32::from(raw),
            (true, Width::Byte) => i32::from(i8::from_le_bytes([low])),
            (true, Width::Word) => i32::from(i16::from_le_bytes([low, high])),
        }
    }
}

impl Scale {
    /// `number` scaled, with its unit.
    fn text(&self, number: i32) -> String {
        let scaled = i64::from(number) * i64::from(self.times) + i64::from(self.plus);
        number_text(scaled, self.decimals, self.unit)
    }
}

impl Field {
    /// The name of its value in the register's value `raw`, or the value itself where the map names none.
    pub fn value_text(&self, raw: u16) -> String {
        let value = self.of(raw);
        match self.values.get(usize::from(value)) {
            Some(name) => (*name).to_owned(),
            None => value.to_string(),
        }
    }

    fn said(&self, raw: u16) -> Option<String> {
        field_text(self.name, (self.is_one_bit(), self.of(raw).into()), || self.value_text(raw))
    }
}

impl ChipRegister {
    /// Its value `raw` in words: a number with its unit, `3.700 V`, or the names of the bits that are set, `SCD, CUV`.
    pub fn text(&self, raw: u32) -> String {
        match &self.value {
            ChipValue::Number(scale) => {
                let scaled = scale.scaled(self.number(raw, scale.signed));
                number_text(scaled, scale.decimals, &scale.unit)
            }
            ChipValue::Bits(fields) => bits_text(
                fields.iter().filter_map(|field| field.said(raw)).collect(),
                raw & self.width.highest() & !self.known_bits(),
            ),
        }
    }
}

impl ChipField {
    /// The name of its value in the register's value `raw`, or the value itself where the map names none.
    pub fn value_text(&self, raw: u32) -> String {
        let value = self.of(raw);
        let name = usize::try_from(value).ok().and_then(|at| self.values.get(at));
        name.map_or_else(|| value.to_string(), |name| name.clone().into_owned())
    }

    fn said(&self, raw: u32) -> Option<String> {
        field_text(&self.name, (self.is_one_bit(), self.of(raw)), || self.value_text(raw))
    }
}

/// `scaled` with its last `decimals` digits after the point, and its unit.
fn number_text(scaled: i64, decimals: u8, unit: &str) -> String {
    let sign = if scaled < 0 { "-" } else { "" };
    let digits = scaled.unsigned_abs();
    let one = 10u64.saturating_pow(u32::from(decimals));
    let (whole, rest) = (digits / one, digits % one);
    let mut text = format!("{sign}{whole}");
    if decimals > 0 {
        text.push_str(&format!(".{rest:0>places$}", places = usize::from(decimals)));
    }
    if !unit.is_empty() {
        text.push(' ');
        text.push_str(unit);
    }
    text
}

/// What the fields `set` say, then the bits `reserved` that no field has.
fn bits_text(mut set: Vec<String>, reserved: u32) -> String {
    if reserved != 0 {
        set.push(format!("reserved bits 0x{reserved:04x}"));
    }
    if set.is_empty() { "no bit set".to_owned() } else { set.join(", ") }
}

/// What the field `name` adds to its register's text: its name when its one bit is set, its name and value for a
/// wider field.
fn field_text(name: &str, (is_one_bit, value): (bool, u32), value_text: impl FnOnce() -> String) -> Option<String> {
    if is_one_bit {
        (value == 1).then(|| name.to_owned())
    } else {
        Some(format!("{name} {}", value_text()))
    }
}
