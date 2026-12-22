//! How the timeline draws an item its type's [Describe] tells (AI-20): the act of the Who track (AI-8), the
//! transaction of a bus's I2C track (I2C-2), a UART's received chunk (UART-2), a burst of a bursts lane (TL-15) and a
//! CAN bus's received frame (CAN-2).
//! Its label is the line, its colour the class, its tooltip's title the line again: what `capture.items` gives an
//! agent. Its cells are its fields, for the event table (TL-18), and its numbers those fields that count, for the
//! histogram (TL-19) and a rate's filter (TL-17).

use eventfull_view::Texts;
use eventfull_view::card::Mark;
use eventfull_view::decode::{Cells, Decoder, Decoders, ItemType, NumberField, Tooltip};
use std::sync::Arc;
use sw_describe::{Describe, Describers, FieldValue};

/// The decoders of the item types `describers` tell.
pub fn decoders(describers: &Describers) -> Decoders {
    let mut decoders = Decoders::default();
    for describer in describers.iter() {
        let kind = describer.kind();
        decoders.register(ItemType::new(kind.krate, kind.path), Arc::new(Described(Arc::clone(describer))));
    }
    decoders
}

/// Draws the items one [Describe] tells.
struct Described(Arc<dyn Describe>);

impl Decoder for Described {
    fn labels(&self, payload: &[u8], flags: u32, digits: u8, out: &mut Texts) {
        let Some(told) = self.0.describe(payload, flags, digits) else {
            return;
        };
        out.list_str(&told.line);
        if !told.short.is_empty() {
            out.list_str(&told.short);
        }
    }

    fn category(&self, payload: &[u8], flags: u32) -> Option<u8> {
        self.0.describe(payload, flags, 0).map(|told| told.class)
    }

    fn tooltip(&self, payload: &[u8], flags: u32, digits: u8, out: &mut Tooltip) {
        let Some(told) = self.0.describe(payload, flags, digits) else {
            return;
        };
        let mark = Mark::Category(told.class);
        out.title(format_args!("{}", told.line), mark);
        for row in told.rows() {
            let drawn = out.row(row.name, format_args!("{}", row.text));
            let drawn = if row.unit.is_empty() { drawn } else { drawn.unit(row.unit) };
            if row.marked {
                drawn.mark(mark);
            }
        }
    }

    fn cells(&self, payload: &[u8], flags: u32, out: &mut Cells) -> bool {
        let Some(told) = self.0.describe(payload, flags, 0) else {
            return false;
        };
        for field in told.fields() {
            match &field.value {
                FieldValue::Text(text) => out.text(field.name, format_args!("{text}")),
                FieldValue::Number { value, unit } => out.number(field.name, *value, unit),
                FieldValue::Integer { value, .. } => out.int(field.name, *value),
                FieldValue::Flag(flag) => out.flag(field.name, *flag),
            }
        }
        true
    }

    fn about(&self, name: &str) -> Option<&str> {
        self.0.about(name)
    }

    fn numbers(&self, payload: &[u8], flags: u32, out: &mut Vec<NumberField>) {
        if let Some(told) = self.0.describe(payload, flags, 0) {
            out.extend(told.numbers().map(|(name, _, unit)| NumberField::with_unit(name, unit)));
        }
    }

    fn number(&self, payload: &[u8], flags: u32, path: &str) -> Option<f64> {
        let told = self.0.describe(payload, flags, 0)?;
        told.numbers().find(|(name, ..)| *name == path).map(|(_, value, _)| value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_view::decode::DecoderKind;
    use sw_describe::{Description, ItemKind};

    /// Tells a payload of one byte: odd ones of class 1, with a marked row and a number.
    struct Bytes;

    impl Describe for Bytes {
        fn kind(&self) -> ItemKind {
            ItemKind { krate: "tests", path: "One" }
        }

        fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
            let [byte] = payload else { return None };
            let odd = byte % 2 == 1;
            let mut told = Description::new(format!("one {byte}"), format!("{byte}"), u8::from(odd));
            told.row("value", byte.to_string()).unit("B");
            if odd {
                told.row("odd", "yes".to_owned()).mark();
            }
            told.field("value", FieldValue::Number { value: f64::from(*byte), unit: "B" });
            told.text("name", format!("byte {byte}"));
            Some(told)
        }
    }

    #[test]
    fn an_item_is_labelled_by_its_line_then_its_short_label_and_coloured_by_its_class() {
        let decoder = Described(Arc::new(Bytes));
        let mut texts = Texts::default();
        let start = texts.list_start();
        decoder.labels(&[3], 0, 3, &mut texts);
        let labels: Vec<_> = texts.list(texts.list_since(start)).map(str::to_owned).collect();
        assert_eq!(labels, ["one 3", "3"]);
        assert_eq!(decoder.category(&[3], 0), Some(1));
        assert_eq!(decoder.category(&[2], 0), Some(0));
        assert_eq!(decoder.category(&[2, 2], 0), None, "a payload that is no item has no class");
    }

    #[test]
    fn its_numbers_are_the_fields_that_count() {
        let decoder = Described(Arc::new(Bytes));
        let mut numbers = Vec::new();
        decoder.numbers(&[3], 0, &mut numbers);
        assert_eq!(numbers, [NumberField::with_unit("value", "B")]);
        assert_eq!(decoder.number(&[3], 0, "value"), Some(3.0));
        assert_eq!(decoder.number(&[3], 0, "name"), None, "a text is no number");
    }

    #[test]
    fn each_describer_decodes_its_own_type() {
        let mut describers = Describers::default();
        describers.register(Arc::new(Bytes));
        let decoders = decoders(&describers);
        let kind = |path| decoders.for_type(Some(&ItemType::new("tests", path))).kind();
        assert_eq!(kind("One"), DecoderKind::Registered);
        assert_eq!(kind("Other"), DecoderKind::Bytes);
    }
}
