//! The fields a type of items can have, told before any item is read: the columns of a table of them (FILE-17).

use crate::{Field, FieldValue};

/// A field the items of a type can have: its name, its unit and what its value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldDef {
    /// Its name, as each [Field] of it has: `peak`.
    pub name: &'static str,
    /// Its unit; empty for none.
    pub unit: &'static str,
    /// What its value is.
    pub kind: FieldKind,
}

/// What the value of a field is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// A [FieldValue::Text].
    Text,
    /// Bytes, told as a [FieldValue::Text] in hex with a space between two: `01 A0 FF`.
    Bytes,
    /// A [FieldValue::Number].
    Number,
    /// A [FieldValue::Integer].
    Integer,
    /// A [FieldValue::Flag].
    Flag,
}

impl FieldDef {
    /// The text `name`.
    pub const fn text(name: &'static str) -> Self {
        Self { name, unit: "", kind: FieldKind::Text }
    }

    /// The bytes `name`, told in hex.
    pub const fn bytes(name: &'static str) -> Self {
        Self { name, unit: "", kind: FieldKind::Bytes }
    }

    /// The number `name` in `unit`; empty for a ratio.
    pub const fn number(name: &'static str, unit: &'static str) -> Self {
        Self { name, unit, kind: FieldKind::Number }
    }

    /// The whole number `name` in `unit`; empty for none.
    pub const fn integer(name: &'static str, unit: &'static str) -> Self {
        Self { name, unit, kind: FieldKind::Integer }
    }

    /// The yes or no `name`.
    pub const fn flag(name: &'static str) -> Self {
        Self { name, unit: "", kind: FieldKind::Flag }
    }

    /// Whether `field` is one of these: of this name, this unit and a value of this kind.
    pub fn takes(&self, field: &Field) -> bool {
        let of_kind = match (&field.value, self.kind) {
            (FieldValue::Text(_), FieldKind::Text) | (FieldValue::Flag(_), FieldKind::Flag) => true,
            (FieldValue::Text(text), FieldKind::Bytes) => bytes_of_hex(text).is_some(),
            (FieldValue::Number { unit, .. }, FieldKind::Number) | (FieldValue::Integer { unit, .. }, FieldKind::Integer) => {
                *unit == self.unit
            }
            _ => false,
        };
        of_kind && field.name == self.name
    }
}

/// The bytes `text` writes in hex, a space between two: `01 A0 FF`. `None` for any other text.
pub fn bytes_of_hex(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    let byte = |pair: &str| {
        let two = pair.len() == 2 && pair.bytes().all(|digit| digit.is_ascii_hexdigit());
        two.then(|| u8::from_str_radix(pair, 16).ok()).flatten()
    };
    text.split(' ').map(byte).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DECIMALS;

    #[test]
    fn a_field_is_taken_by_its_name_kind_and_unit() {
        let field = |name: &'static str, value| Field { name: name.into(), value, decimals: DECIMALS };
        let integer = |unit: &'static str| FieldValue::Integer { value: 4, unit: unit.into() };
        let length = FieldDef::integer("length", "B");
        assert!(length.takes(&field("length", integer("B"))));
        assert!(!length.takes(&field("size", integer("B"))), "another name");
        assert!(!length.takes(&field("length", integer("ms"))), "another unit");
        assert!(!length.takes(&field("length", FieldValue::Flag(true))), "another kind");
        let read = FieldDef::bytes("read");
        assert!(read.takes(&field("read", FieldValue::Text("71".to_owned()))));
        assert!(!read.takes(&field("read", FieldValue::Text("none of 1".to_owned()))), "a text that is no bytes");
    }

    #[test]
    fn hex_reads_back_as_its_bytes() {
        assert_eq!(bytes_of_hex("01 A0 ff").as_deref(), Some([0x01, 0xA0, 0xFF].as_slice()));
        assert_eq!(bytes_of_hex("").as_deref(), Some([].as_slice()));
        for other in ["1", "01  02", "+1", "01 0x", "0102", "éa"] {
            assert_eq!(bytes_of_hex(other), None, "{other:?}");
        }
    }
}
