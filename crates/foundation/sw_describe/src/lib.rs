//! What a person and an agent read of an item (AI-20): its line, a shorter label, its class, the rows of its details
//! and its fields. The domain crate that owns an item type writes it once, through [Describe]; the timeline draws it,
//! `capture.items` answers with it.

mod field_def;
mod number;
mod row;

pub use exact_units::format::Decimals;
pub use field_def::{FieldDef, FieldKind, bytes_of_hex};
pub use number::{DECIMALS, count};
pub use row::{Place, Row, Tone};

use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;

/// The type of the items a [Describe] tells: the crate that defines it and its path there, as a track names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemKind {
    /// The id of the crate that defines the type: `sw_items`.
    pub krate: &'static str,
    /// The type's path in its crate: `I2cCall`.
    pub path: &'static str,
}

impl ItemKind {
    /// The type's own name, the last part of its path: what a filter of items names it by.
    pub fn name(&self) -> &'static str {
        self.path.rsplit("::").next().unwrap_or(self.path)
    }
}

/// Tells the items of one type as text, the same for a person and an agent.
pub trait Describe: Send + Sync {
    /// The type of the items it tells.
    fn kind(&self) -> ItemKind;

    /// The item of `payload`, with the flags of its track, its floats to `digits` significant digits. `None` for a
    /// payload that is no item of [Self::kind].
    fn describe(&self, payload: &[u8], flags: u32, digits: u8) -> Option<Description>;

    /// The labels of the item of `payload` where its line does not fit, longest first: the line cut shorter and shorter. A
    /// lane takes the [short one](Description::short) only after them. None, by default.
    fn shortened(&self, _payload: &[u8]) -> Vec<String> {
        Vec::new()
    }

    /// What a lane of its items holds: the line in the lane's head. `None`, by default, says their kind alone
    /// there: `events`.
    fn holds(&self) -> Option<Holds> {
        None
    }

    /// Every field its items can have, in the order they are told: the columns of a table, known before any item is read
    /// (FILE-17). `None`, by default, for a type whose items name their fields themselves.
    fn fields(&self) -> Option<&'static [FieldDef]> {
        None
    }

    /// Whether a lane draws its items in rows by what [Self::row_of] says: the connections of a capture, a row each. False,
    /// by default: items that overlap are packed into the fewest rows.
    fn has_rows(&self) -> bool {
        false
    }

    /// The name of the row the item of `payload` lies in; `None` for one without, which share a row.
    fn row_of(&self, _payload: &[u8]) -> Option<String> {
        None
    }

    /// What the field `name` of its items measures, in plain words: the tooltip over a table's column. `None`, by
    /// default, leaves the field its name alone.
    fn about(&self, _name: &str) -> Option<&str> {
        None
    }
}

/// What `fields`, each a name and its meaning, says of the field `name`: the answer of [Describe::about] for a describer
/// with a list of them.
#[must_use]
pub fn meaning(fields: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    fields.iter().find(|(field, _)| *field == name).map(|(_, meaning)| *meaning)
}

/// The most pieces of an item that [starts] begins with: more than the widest label of a lane holds.
const LABEL_PIECES_MAX: usize = 48;

/// Ever shorter starts of `pieces`, such as the bytes of an item, down to the first one alone: what [Describe::shortened] cuts a
/// label to. Each is about an eighth shorter than the one before, so a long item has few; none is all of `pieces`.
pub fn starts<T>(pieces: &[T]) -> impl Iterator<Item = &[T]> {
    let shorter = |kept: &[T]| kept.len().saturating_sub((kept.len() / 8).max(1));
    let most = shorter(pieces).min(LABEL_PIECES_MAX);
    let first = pieces.get(..most).filter(|first| !first.is_empty());
    std::iter::successors(first, move |kept| kept.get(..shorter(kept)).filter(|next| !next.is_empty()))
}

/// What a lane of one type of items holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holds {
    /// In a word or three: `CAN frames`.
    pub text: &'static str,
    /// In a sentence, on hover.
    pub hover: &'static str,
}

/// An item as text: its line, its label for a narrow span, its class, the rows of its details and its fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Description {
    /// The item in one line: its label where it fits, the line `capture.items` gives.
    pub line: String,
    /// What the item is, over its details; `None` where that is the line.
    pub title: Option<String>,
    /// The kind of item it is among those of its track, as people name it: `0x123`, `burst`. A card says how long ago
    /// the last one of its kind was; `None` says nothing of it.
    pub like: Option<String>,
    /// Its label where the line does not fit; empty for none.
    pub short: String,
    /// Its class among the items of its type, 0 the usual one: what a lane colours it by.
    pub class: u8,
    /// It tells of trouble, which no row at the title's right says ([Self::trouble]).
    trouble: bool,
    rows: Vec<Row>,
    fields: Vec<Field>,
}

/// One field of an item: a table's cell, a filter's operand, a number a histogram counts.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Its name, as a filter names it: `peak`.
    pub name: Cow<'static, str>,
    /// Its value.
    pub value: FieldValue,
    /// The decimals a person reads it with.
    pub decimals: Decimals,
}

/// The value of a [Field].
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    /// A text.
    Text(String),
    /// A number in `unit`; empty for a ratio.
    Number {
        /// The number.
        value: f64,
        /// Its unit; empty for none.
        unit: Cow<'static, str>,
    },
    /// A whole number in `unit`.
    Integer {
        /// The number.
        value: i64,
        /// Its unit; empty for none.
        unit: Cow<'static, str>,
    },
    /// Yes or no.
    Flag(bool),
}

impl fmt::Display for FieldValue {
    /// The value with its unit as an agent and a filter read it, every digit it has: `0.25`, `5 ms`, `4 B`, `true`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldValue::Text(text) => f.write_str(text),
            FieldValue::Number { value, unit } if unit.is_empty() => write!(f, "{value}"),
            FieldValue::Number { value, unit } => write!(f, "{value} {unit}"),
            FieldValue::Integer { value, unit } if unit.is_empty() => write!(f, "{value}"),
            FieldValue::Integer { value, unit } => write!(f, "{value} {unit}"),
            FieldValue::Flag(flag) => write!(f, "{flag}"),
        }
    }
}

impl FieldValue {
    /// The value as a number with its unit; `None` for a text or a flag.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a count past 2^53 is drawn and counted as near as an f64 holds it"
    )]
    pub fn number(&self) -> Option<(f64, &str)> {
        match self {
            FieldValue::Number { value, unit } => Some((*value, unit)),
            FieldValue::Integer { value, unit } => Some((*value as f64, unit)),
            FieldValue::Text(_) | FieldValue::Flag(_) => None,
        }
    }
}

impl Description {
    /// An item told by `line`, `short` where the line does not fit, of class `class`.
    pub fn new(line: String, short: String, class: u8) -> Self {
        Self {
            line,
            title: None,
            like: None,
            short,
            class,
            trouble: false,
            rows: Vec::new(),
            fields: Vec::new(),
        }
    }

    /// Titles its details `title`, where the line says what the rows say too.
    #[must_use]
    pub fn titled(mut self, title: String) -> Self {
        self.title = Some(title);
        self
    }

    /// Says it is one of the items `kind` of its track.
    #[must_use]
    pub fn like(mut self, kind: String) -> Self {
        self.like = Some(kind);
        self
    }

    /// Says whether it tells of trouble, for one whose card has no value in [Tone::Error] to say so.
    #[must_use]
    pub fn trouble(mut self, is_trouble: bool) -> Self {
        self.trouble = is_trouble;
        self
    }

    /// Whether the item tells of trouble: a line error, a chip that did not answer, a value a check calls bad. A keep rule keeps
    /// the data around such items (REC-27).
    pub fn is_trouble(&self) -> bool {
        self.trouble || self.rows.iter().any(|row| row.place == Place::Key(Tone::Error))
    }

    /// Whether the item tells of something not as asked, such as a command cancelled, or [of trouble](Self::is_trouble) (REC-27).
    pub fn is_warning(&self) -> bool {
        self.is_trouble() || self.rows.iter().any(|row| row.place == Place::Key(Tone::Warn))
    }

    /// Adds the row `name` with `text`, to give a unit, a mark or its place in a card.
    pub fn row(&mut self, name: impl Into<Cow<'static, str>>, text: String) -> &mut Row {
        self.rows.push_mut(Row::new(name, text))
    }

    /// Adds the row `name` with `value` as a person reads it, a number with `decimals`.
    pub fn number(&mut self, name: impl Into<Cow<'static, str>>, value: &FieldValue, decimals: Decimals) -> &mut Row {
        let (text, unit) = number::written(value, decimals);
        let row = self.row(name, text);
        row.unit = unit;
        row
    }

    /// Adds the field `name` with `value`, and the row that writes it with `decimals`.
    pub fn measured(&mut self, name: impl Into<Cow<'static, str>>, value: FieldValue, decimals: Decimals) -> &mut Row {
        let name = name.into();
        self.fields.push(Field { name: name.clone(), value: value.clone(), decimals });
        self.number(name, &value, decimals)
    }

    /// Adds the field `name` with `value`.
    pub fn field(&mut self, name: impl Into<Cow<'static, str>>, value: FieldValue) {
        self.fields.push(Field { name: name.into(), value, decimals: number::DECIMALS });
    }

    /// Adds the field `name`, a text.
    pub fn text(&mut self, name: impl Into<Cow<'static, str>>, text: String) {
        self.field(name, FieldValue::Text(text));
    }

    /// The rows of its details, in order.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Its fields, in order.
    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    /// Its fields that are numbers: name, value and unit.
    pub fn numbers(&self) -> impl Iterator<Item = (&str, f64, &str)> {
        self.fields
            .iter()
            .filter_map(|field| field.value.number().map(|(value, unit)| (&*field.name, value, unit)))
    }
}

/// A [Describe] of the crate that owns its item type, linked into the app: the crate submits it with
/// `inventory::submit!`, so no list names it.
pub struct Linked {
    /// Makes the describer.
    pub make: fn() -> Arc<dyn Describe>,
}

inventory::collect!(Linked);

/// The [Describe] of each item type the app tells: one per type, the first registered.
#[derive(Clone, Default)]
pub struct Describers {
    all: Vec<Arc<dyn Describe>>,
}

impl fmt::Debug for Describers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.all.iter().map(|describer| describer.kind())).finish()
    }
}

impl Describers {
    /// Adds `describer` for its type; a type already told keeps its first.
    pub fn register(&mut self, describer: Arc<dyn Describe>) {
        let kind = describer.kind();
        if self.all.iter().all(|known| known.kind() != kind) {
            self.all.push(describer);
        }
    }

    /// Adds each describer a linked crate submitted as a [Linked].
    pub fn register_linked(&mut self) {
        for linked in inventory::iter::<Linked> {
            self.register((linked.make)());
        }
    }

    /// The describer of the type at `path` of crate `krate`.
    pub fn of(&self, krate: &str, path: &str) -> Option<&Arc<dyn Describe>> {
        self.all.iter().find(|describer| {
            let kind = describer.kind();
            kind.krate == krate && kind.path == path
        })
    }

    /// Every describer, in the order registered.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn Describe>> {
        self.all.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_starts_of_an_item_shrink_to_its_first_piece() {
        let lengths = |pieces: &[u8]| starts(pieces).map(<[u8]>::len).collect::<Vec<_>>();
        assert_eq!(lengths(&[0; 5]), [4, 3, 2, 1], "a short one loses a piece at a time");
        assert_eq!(lengths(&[0; 20])[..3], [18, 16, 14]);
        assert_eq!(lengths(&[0; 512]).first(), Some(&LABEL_PIECES_MAX), "a label holds no more");
        assert_eq!(lengths(&[0; 512]).last(), Some(&1));
        assert!(lengths(&[0]).is_empty() && lengths(&[]).is_empty(), "nothing is left to cut");
    }

    struct Lengths;

    impl Describe for Lengths {
        fn kind(&self) -> ItemKind {
            ItemKind { krate: "tests", path: "inner::Length" }
        }

        fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
            let mut told = Description::new(format!("{} bytes", payload.len()), String::new(), 0);
            told.row("length", payload.len().to_string()).unit("B").mark();
            told.field("length", FieldValue::Integer { value: i64::try_from(payload.len()).ok()?, unit: "B".into() });
            told.text("first", format!("{:?}", payload.first()));
            Some(told)
        }
    }

    inventory::submit!(Linked { make: || Arc::new(Lengths) });

    #[test]
    fn a_describer_a_crate_submitted_is_found() {
        let mut all = Describers::default();
        all.register_linked();
        assert!(all.of("tests", "inner::Length").is_some());
    }

    #[test]
    fn a_type_is_named_by_the_last_part_of_its_path() {
        assert_eq!(Lengths.kind().name(), "Length");
        assert_eq!(ItemKind { krate: "sw_items", path: "I2cCall" }.name(), "I2cCall");
    }

    #[test]
    fn a_type_keeps_the_describer_registered_first() {
        let mut all = Describers::default();
        all.register(Arc::new(Lengths));
        all.register(Arc::new(Lengths));
        assert_eq!(all.iter().count(), 1);
        assert!(all.of("tests", "inner::Length").is_some());
        assert!(all.of("tests", "Length").is_none(), "a type is found by its whole path");
    }

    #[test]
    fn its_numbers_are_the_fields_that_count() {
        let told = Lengths.describe(b"abc", 0, 3).expect("any payload");
        let numbers: Vec<_> = told.numbers().collect();
        assert_eq!(numbers, [("length", 3.0, "B")]);
        let texts: Vec<_> = told.fields().iter().map(|field| field.value.to_string()).collect();
        assert_eq!(texts, ["3 B", "Some(97)"]);
        assert!(told.rows().iter().all(|row| row.marked), "the one row tells the class");
    }

    #[test]
    fn a_measured_field_is_a_row_with_the_decimals_it_states() {
        let mut told = Description::new("one".to_owned(), String::new(), 0);
        let level = FieldValue::Number { value: -12.041, unit: "dB".into() };
        told.measured("level", level.clone(), Decimals::Places(1)).main();
        let [row] = told.rows() else { panic!("one row: {told:?}") };
        assert_eq!((&*row.name, row.text.as_str(), &*row.unit, row.place), ("level", "−12.0", "dB", Place::Main));
        let [field] = told.fields() else { panic!("one field: {told:?}") };
        assert_eq!((&field.value, field.decimals), (&level, Decimals::Places(1)), "the field keeps every digit");
    }

    #[test]
    fn an_item_tells_of_trouble_by_its_own_word_or_a_value_in_red() {
        let plain = || Description::new("one".to_owned(), String::new(), 1);
        assert!(!plain().is_trouble(), "a class alone is no trouble");
        assert!(plain().trouble(true).is_trouble());
        let mut told = plain();
        told.row("ended", String::new()).outcome(Tone::Warn);
        assert!(!told.is_trouble(), "a cancelled command is no fault");
        told.row("ended", String::new()).outcome(Tone::Error);
        assert!(told.is_trouble());
    }

    #[test]
    fn a_row_has_one_place_in_a_card() {
        let mut told = Description::new("one".to_owned(), String::new(), 0);
        assert_eq!(told.row("plain", String::new()).place, Place::Rest);
        assert_eq!(told.row("size", String::new()).main().key().place, Place::Key(Tone::Plain));
        assert_eq!(told.row("ended", String::new()).outcome(Tone::Error).place, Place::Key(Tone::Error));
        assert_eq!(told.row("path", String::new()).in_title().place, Place::Title);
    }
}
