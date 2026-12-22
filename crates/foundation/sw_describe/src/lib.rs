//! What a person and an agent read of an item (AI-20): its line, a shorter label, its class, the rows of its details
//! and its fields. The domain crate that owns an item type writes it once, through [Describe]; the timeline draws it,
//! `capture.items` answers with it.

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

    /// What a lane of its items holds: the line in the lane's head. `None`, by default, shows the type's name there.
    fn holds(&self) -> Option<Holds> {
        None
    }

    /// What the field `name` of its items measures, in plain words: the tooltip over a table's column. `None`, by
    /// default, leaves the field its name alone.
    fn about(&self, _name: &str) -> Option<&str> {
        None
    }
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
    /// The item in one line: its label where it fits, the title of its details, the line `capture.items` gives.
    pub line: String,
    /// Its label where the line does not fit; empty for none.
    pub short: String,
    /// Its class among the items of its type, 0 the usual one: what a lane colours it by.
    pub class: u8,
    rows: Vec<Row>,
    fields: Vec<Field>,
}

/// One row of an item's details: a name, a text in the unit given, marked when it tells why the item is of its class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// What the row tells: `outcome`.
    pub name: &'static str,
    /// Its value as text, without its unit.
    pub text: String,
    /// The unit of [Self::text]; empty for none.
    pub unit: &'static str,
    /// It tells why the item is of its class: a lane marks it with the class's colour.
    pub marked: bool,
}

impl Row {
    /// Gives the row the unit `unit`.
    pub fn unit(&mut self, unit: &'static str) -> &mut Self {
        self.unit = unit;
        self
    }

    /// Marks the row as telling the item's class.
    pub fn mark(&mut self) -> &mut Self {
        self.marked = true;
        self
    }
}

/// One field of an item: a table's cell, a filter's operand, a number a histogram counts.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Its name, as a filter names it: `peak`.
    pub name: &'static str,
    /// Its value.
    pub value: FieldValue,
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
        unit: &'static str,
    },
    /// A whole number in `unit`.
    Integer {
        /// The number.
        value: i64,
        /// Its unit; empty for none.
        unit: &'static str,
    },
    /// Yes or no.
    Flag(bool),
}

impl fmt::Display for FieldValue {
    /// The value with its unit: `0.25`, `5 ms`, `4 B`, `true`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldValue::Text(text) => f.write_str(text),
            FieldValue::Number { value, unit: "" } => write!(f, "{value}"),
            FieldValue::Number { value, unit } => write!(f, "{value} {unit}"),
            FieldValue::Integer { value, unit: "" } => write!(f, "{value}"),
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
    pub fn number(&self) -> Option<(f64, &'static str)> {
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
        Self { line, short, class, rows: Vec::new(), fields: Vec::new() }
    }

    /// Adds the row `name` with `text`, to give a unit or a mark.
    pub fn row(&mut self, name: &'static str, text: String) -> &mut Row {
        self.rows.push_mut(Row { name, text, unit: "", marked: false })
    }

    /// Adds the field `name` with `value`.
    pub fn field(&mut self, name: &'static str, value: FieldValue) {
        self.fields.push(Field { name, value });
    }

    /// Adds the field `name`, a text.
    pub fn text(&mut self, name: &'static str, text: String) {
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
    pub fn numbers(&self) -> impl Iterator<Item = (&'static str, f64, &'static str)> + '_ {
        self.fields
            .iter()
            .filter_map(|field| field.value.number().map(|(value, unit)| (field.name, value, unit)))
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

    struct Lengths;

    impl Describe for Lengths {
        fn kind(&self) -> ItemKind {
            ItemKind { krate: "tests", path: "inner::Length" }
        }

        fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
            let mut told = Description::new(format!("{} bytes", payload.len()), String::new(), 0);
            told.row("length", payload.len().to_string()).unit("B").mark();
            told.field("length", FieldValue::Integer { value: i64::try_from(payload.len()).ok()?, unit: "B" });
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
}
