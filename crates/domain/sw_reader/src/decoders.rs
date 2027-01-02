//! How the timeline draws an item its type's [Describe] tells (AI-20): the act of the Who track (AI-8), the
//! transaction of a bus's I2C track (I2C-2), a UART's received chunk (UART-2), a burst of a bursts lane (TL-15) and a
//! CAN bus's received frame (CAN-2).
//! Its label is the line, what `capture.items` gives an agent, or as much of it as fits, and its colour the class. Its card is titled by what it
//! is, with its key value at the right and its main rows first; what the title says is no row. Its cells are its fields, for the event table (TL-18), and its numbers those fields that count, for the
//! histogram (TL-19) and a rate's filter (TL-17).

use eventfull_view::Texts;
use eventfull_view::card::{Mark, Tone as CardTone};
use eventfull_view::decode::{Cells, Decoder, Decoders, ItemType, NumberField, Tooltip, packet_type};
use eventfull_view::known_types::KnownTypes;
use std::sync::Arc;
use sw_describe::{Describe, Describers, FieldValue, Place, Tone};

/// What the inspector calls the app where a definition is the app's own.
const APP: &str = "Scopewright";

/// The decoders of the item types `describers` tell, which read a type the file only names by the definitions `known`
/// to the app (PLAT-77).
pub fn decoders(describers: &Describers, known: Option<&'static ww_snapshots::Set>) -> Decoders {
    let mut decoders = described(describers);
    if let Some(known) = known {
        decoders.set_known_types(KnownTypes::new(APP, known));
    }
    decoders
}

/// The decoders of the item types `describers` tell. A camera's packet keeps eventfull's own, which draws it when its frame
/// shows and not when it was decoded: a [Describe] tells no such time.
fn described(describers: &Describers) -> Decoders {
    let mut decoders = Decoders::default();
    for describer in describers.iter() {
        let kind = describer.kind();
        let item = ItemType::new(kind.krate, kind.path);
        if item != packet_type() {
            decoders.register(item, Arc::new(Described(Arc::clone(describer))));
        }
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
        for label in self.0.shortened(payload) {
            out.list_str(&label);
        }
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
        out.title(format_args!("{}", told.title.as_deref().unwrap_or(&told.line)), mark);
        for row in told.rows() {
            let drawn = out.row(&*row.name, format_args!("{}", row.text));
            let drawn = if row.unit.is_empty() { drawn } else { drawn.unit(&row.unit) };
            let drawn = if row.marked { drawn.mark(mark) } else { drawn };
            match row.place {
                Place::Rest => {}
                Place::Main => {
                    drawn.main();
                }
                Place::Title => {
                    drawn.in_title();
                }
                Place::Key(tone) => {
                    drawn.outcome(card_tone(tone));
                }
            }
        }
    }

    fn item_kind(&self, payload: &[u8], flags: u32, out: &mut String) -> bool {
        let kind = self.0.describe(payload, flags, 0).and_then(|told| told.like);
        kind.inspect(|kind| out.push_str(kind)).is_some()
    }

    fn keyed(&self) -> bool {
        self.0.has_rows()
    }

    fn key(&self, payload: &[u8], _flags: u32, out: &mut String) -> bool {
        self.0.row_of(payload).inspect(|row| out.push_str(row)).is_some()
    }

    fn cells(&self, payload: &[u8], flags: u32, out: &mut Cells) -> bool {
        let Some(told) = self.0.describe(payload, flags, 0) else {
            return false;
        };
        for field in told.fields() {
            match &field.value {
                FieldValue::Text(text) => out.text(&field.name, format_args!("{text}")),
                FieldValue::Number { value, unit } => out.number(&field.name, *value, unit),
                FieldValue::Integer { value, .. } => out.int(&field.name, *value),
                FieldValue::Flag(flag) => out.flag(&field.name, *flag),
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

/// The card's tone of `tone`.
fn card_tone(tone: Tone) -> CardTone {
    match tone {
        Tone::Plain => CardTone::Plain,
        Tone::Warn => CardTone::Warn,
        Tone::Error => CardTone::Error,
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
            let told = Description::new(format!("one {byte}"), format!("{byte}"), u8::from(odd));
            let mut told = if odd {
                told.titled("odd one".to_owned()).like("odd".to_owned())
            } else {
                told
            };
            told.row("name", "said".to_owned()).in_title();
            told.row("rest", "later".to_owned());
            told.row("value", byte.to_string()).unit("B").outcome(Tone::Error);
            if odd {
                told.row("odd", "yes".to_owned()).mark().main();
            }
            told.field("value", FieldValue::Number { value: f64::from(*byte), unit: "B".into() });
            told.text("name", format!("byte {byte}"));
            Some(told)
        }

        fn shortened(&self, payload: &[u8]) -> Vec<String> {
            // one of them tells of more than its number
            if payload == [7] { vec!["one…".to_owned()] } else { Vec::new() }
        }

        fn has_rows(&self) -> bool {
            true
        }

        fn row_of(&self, payload: &[u8]) -> Option<String> {
            matches!(payload, [_]).then(|| "ones".to_owned())
        }
    }

    #[test]
    fn an_item_is_labelled_by_its_line_then_its_short_label_and_coloured_by_its_class() {
        let decoder = Described(Arc::new(Bytes));
        let labels = |byte: u8| {
            let mut texts = Texts::default();
            let start = texts.list_start();
            decoder.labels(&[byte], 0, 3, &mut texts);
            texts.list(texts.list_since(start)).map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(labels(3), ["one 3", "3"]);
        assert_eq!(labels(7), ["one 7", "one…", "7"], "what it is cut to comes before the short label");
        assert_eq!(decoder.category(&[3], 0), Some(1));
        assert_eq!(decoder.category(&[2], 0), Some(0));
        assert_eq!(decoder.category(&[2, 2], 0), None, "a payload that is no item has no class");
    }

    #[test]
    fn its_card_has_the_title_the_key_value_and_the_main_rows_first() {
        let decoder = Described(Arc::new(Bytes));
        let mut tooltip = Tooltip::default();
        tooltip.item(0);
        decoder.tooltip(&[3], 0, 3, &mut tooltip);
        let item = tooltip.items().next().expect("one item");
        let card = item.quick();
        assert_eq!(card.title, "odd one");
        let key = card.key.expect("a key value");
        assert_eq!((key.value, key.unit, key.tone), ("3", "B", CardTone::Error));
        let names: Vec<_> = card.fields.iter().flatten().map(|row| &*row.name).collect();
        assert_eq!(names, ["odd", "rest"], "the main row first, and none for what the title says");
        tooltip.clear();
        tooltip.item(0);
        decoder.tooltip(&[2], 0, 3, &mut tooltip);
        let plain = tooltip.items().next().expect("one item");
        assert_eq!(plain.quick().title, "one 2", "an item without a title has its line");
    }

    #[test]
    fn it_is_of_the_kind_its_describer_names() {
        let decoder = Described(Arc::new(Bytes));
        let mut kind = String::new();
        assert!(decoder.item_kind(&[3], 0, &mut kind));
        assert_eq!(kind, "odd");
        assert!(!decoder.item_kind(&[2], 0, &mut String::new()), "one that names none");
    }

    #[test]
    fn its_items_lie_in_the_rows_its_describer_names() {
        let decoder = Described(Arc::new(Bytes));
        let mut row = String::new();
        assert!(decoder.keyed());
        assert!(decoder.key(&[3], 0, &mut row));
        assert_eq!(row, "ones");
        assert!(!decoder.key(&[], 0, &mut String::new()), "one that is no item has none");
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
        let decoders = described(&describers);
        let kind = |path| decoders.for_type(Some(&ItemType::new("tests", path))).kind();
        assert_eq!(kind("One"), DecoderKind::Registered);
        assert_eq!(kind("Other"), DecoderKind::Bytes);
    }
}
