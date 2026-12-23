//! Values as a person reads them.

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
                let mut set: Vec<String> = fields.iter().filter_map(|field| field.said(raw)).collect();
                let reserved = raw & !self.known_bits();
                if reserved != 0 {
                    set.push(format!("reserved bits 0x{reserved:04x}"));
                }
                if set.is_empty() { "no bit set".to_owned() } else { set.join(", ") }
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
        let sign = if scaled < 0 { "-" } else { "" };
        let digits = scaled.unsigned_abs();
        let one = 10u64.saturating_pow(u32::from(self.decimals));
        let (whole, rest) = (digits / one, digits % one);
        if self.decimals == 0 {
            format!("{sign}{whole} {}", self.unit)
        } else {
            format!("{sign}{whole}.{rest:0>places$} {}", self.unit, places = usize::from(self.decimals))
        }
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

    /// What it adds to its register's text: its name when its one bit is set, its name and value for a wider field.
    fn said(&self, raw: u16) -> Option<String> {
        if self.is_one_bit() {
            (self.of(raw) == 1).then(|| self.name.to_owned())
        } else {
            Some(format!("{} {}", self.name, self.value_text(raw)))
        }
    }
}
