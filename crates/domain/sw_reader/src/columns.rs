//! The fields of a track's items as the columns of a table (FILE-17): known from the definition of the items' type before
//! any item is read, and the same for each of them.

use crate::typed::{self, Typed};
use crate::value::{Decoded, ItemDecoder, ItemNumber, ItemType, ItemValue};
use core::fmt::Display;
use sw_describe::{Description, FieldDef, FieldKind, FieldValue, bytes_of_hex};

/// The column of the fields of a type that does not declare them.
pub const FIELDS_COLUMN: &str = "Fields";
/// The column of the fields a type tells beside those it declares.
pub const OTHER_FIELDS_COLUMN: &str = "Other fields";
/// Stands between two fields told in one text.
const FIELDS_SEPARATOR: &str = "; ";

/// A column of the fields of a track's items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldColumn {
    /// Its name: the field's path in the item, `msg.type`.
    pub name: String,
    /// The unit of its numbers; empty for none.
    pub unit: String,
    /// What it is, as its type says; empty where that says nothing.
    pub about: String,
    /// What its cells are.
    pub kind: ColumnKind,
}

/// What the cells of a [FieldColumn] are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    /// Yes or no.
    Bool,
    /// Whole numbers.
    Int {
        /// The least one its type holds.
        min: i128,
        /// The greatest one its type holds.
        max: i128,
    },
    /// Floats of 32 bits.
    F32,
    /// Floats of 64 bits.
    F64,
    /// Texts.
    Text,
    /// Bytes.
    Bytes,
}

/// The value of an item in a [FieldColumn], of the column's kind.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldCell {
    /// The item does not have the field.
    Empty,
    /// Yes or no.
    Bool(bool),
    /// A whole number.
    Int(i128),
    /// A float of 32 bits.
    F32(f32),
    /// A float of 64 bits.
    F64(f64),
    /// A text.
    Text(String),
    /// Bytes.
    Bytes(Vec<u8>),
}

impl FieldCell {
    /// The number it is; `None` for a yes or no, a text and bytes.
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            #[expect(
                clippy::cast_precision_loss,
                reason = "a number of more than 53 bits is told to the digits an f64 holds"
            )]
            Self::Int(whole) => Some(*whole as f64),
            Self::F32(number) => Some(f64::from(*number)),
            Self::F64(number) => Some(*number),
            Self::Empty | Self::Bool(_) | Self::Text(_) | Self::Bytes(_) => None,
        }
    }

    /// The number it is in `column`, which tells its unit.
    pub(crate) fn number_in<'c>(&self, column: &'c FieldColumn) -> Option<ItemNumber<'c>> {
        Some(ItemNumber { number: self.number()?, unit: column.unit.as_str().into() })
    }
}

/// The columns of the fields of a track's items, and how each item fills them ([ItemDecoder::fields]).
#[derive(Clone, Debug)]
pub struct ItemColumns {
    columns: Vec<FieldColumn>,
    of: Of,
}

#[derive(Clone, Debug)]
enum Of {
    /// The fields a describer declares, then one text of those it tells beside them.
    Told(&'static [FieldDef]),
    /// The parts of a type of an API, one for each column.
    Typed(Vec<Typed>),
    /// One text of all fields.
    Whole,
    /// Bytes without a type: no fields.
    Untyped,
}

impl ItemDecoder {
    /// The columns of its items' fields, from the definition of their type: no item is read for them.
    pub fn fields(&self) -> ItemColumns {
        match &self.of {
            ItemType::Told(describer) => ItemColumns::told(describer.fields()),
            ItemType::Device { api, ty } => {
                let (columns, parts) = typed::columns(api, ty).into_iter().unzip();
                ItemColumns { columns, of: Of::Typed(parts) }
            }
            ItemType::Signals(_) => ItemColumns::told(Some(crate::bank::FIELDS)),
            // a series is read as samples; its items as a table are one text each
            ItemType::Numbers(_) => ItemColumns { columns: vec![text_column(FIELDS_COLUMN)], of: Of::Whole },
            ItemType::Untyped => ItemColumns { columns: Vec::new(), of: Of::Untyped },
        }
    }
}

impl ItemColumns {
    /// The columns of a described type; `None` where it does not declare its fields.
    fn told(defs: Option<&'static [FieldDef]>) -> Self {
        let rest = if defs.is_some() { OTHER_FIELDS_COLUMN } else { FIELDS_COLUMN };
        let defs = defs.unwrap_or_default();
        let columns = defs.iter().map(declared).chain([text_column(rest)]).collect();
        Self { columns, of: Of::Told(defs) }
    }

    /// The columns, in order.
    pub fn columns(&self) -> &[FieldColumn] {
        &self.columns
    }

    /// What `item` has in each column, in their order; all empty for one that does not decode.
    pub fn cells(&self, item: &ItemValue<'_>) -> Vec<FieldCell> {
        match (&self.of, &item.decoded) {
            (Of::Told(defs), Decoded::Told(told)) => told_cells(defs, told),
            (Of::Typed(parts), Decoded::Value { api, ty, value }) => {
                let (_, value) = crate::value::plain(api, ty, value);
                let cells = parts.iter().zip(&self.columns);
                cells.map(|(part, column)| part.cell(api, column.kind, value)).collect()
            }
            (Of::Whole, _) => {
                let fields = item.fields();
                vec![listed(fields.iter().map(|field| (field.name.as_str(), field.text())))]
            }
            _ => vec![FieldCell::Empty; self.columns.len()],
        }
    }
}

impl ItemColumns {
    /// The number `item` has in each column with the unit it counts in, in their order; `None` where the cell is none. A
    /// quantity whose unit comes with each value is a text in its column, and a number here.
    #[must_use]
    pub fn numbers<'c>(&'c self, item: &ItemValue<'_>) -> Vec<Option<ItemNumber<'c>>> {
        if let (Of::Typed(parts), Decoded::Value { api, ty, value }) = (&self.of, &item.decoded) {
            let (_, value) = crate::value::plain(api, ty, value);
            let of_columns = parts.iter().zip(&self.columns);
            return of_columns.map(|(part, column)| part.number(api, column, value)).collect();
        }
        let cells = self.cells(item);
        cells.iter().zip(&self.columns).map(|(cell, column)| cell.number_in(column)).collect()
    }
}

impl ItemValue<'_> {
    /// The fields its describer tells with the values they have, for a type that does not declare them; none for any other
    /// item, whose [ItemColumns] are known.
    pub fn told_cells(&self) -> Vec<(&str, FieldCell)> {
        let Decoded::Told(told) = &self.decoded else { return Vec::new() };
        told.fields().iter().map(|field| (&*field.name, told_cell(FieldKind::Text, &field.value))).collect()
    }
}

impl ItemColumns {
    /// Whether the type declares its fields: the last column of a described type is then the text of the others.
    pub fn is_declared(&self) -> bool {
        match &self.of {
            Of::Told(defs) => !defs.is_empty(),
            Of::Typed(_) => true,
            Of::Whole | Of::Untyped => false,
        }
    }

    /// Whether the columns are the parts of a type of an API, named as in the type itself.
    pub fn is_typed(&self) -> bool {
        matches!(self.of, Of::Typed(_))
    }
}

/// The column of a declared field.
fn declared(def: &FieldDef) -> FieldColumn {
    let kind = match def.kind {
        FieldKind::Text => ColumnKind::Text,
        FieldKind::Bytes => ColumnKind::Bytes,
        FieldKind::Number => ColumnKind::F64,
        FieldKind::Integer => ColumnKind::Int { min: i64::MIN.into(), max: i64::MAX.into() },
        FieldKind::Flag => ColumnKind::Bool,
    };
    FieldColumn { unit: def.unit.to_owned(), kind, ..text_column(def.name) }
}

/// The column of texts `name`.
fn text_column(name: &str) -> FieldColumn {
    FieldColumn {
        name: name.to_owned(),
        unit: String::new(),
        about: String::new(),
        kind: ColumnKind::Text,
    }
}

/// The fields of `told` in the columns of `defs`, then one text of every field none of them takes.
fn told_cells(defs: &[FieldDef], told: &Description) -> Vec<FieldCell> {
    let mut cells = vec![FieldCell::Empty; defs.len()];
    let mut others = Vec::new();
    for field in told.fields() {
        let mut free = defs.iter().zip(&mut cells).filter(|(_, cell)| matches!(cell, FieldCell::Empty));
        match free.find(|(def, _)| def.takes(field)) {
            Some((def, cell)) => *cell = told_cell(def.kind, &field.value),
            None => others.push((&*field.name, &field.value)),
        }
    }
    cells.push(listed(others.into_iter()));
    cells
}

/// `value` as a declared field of `kind`, which takes it.
fn told_cell(kind: FieldKind, value: &FieldValue) -> FieldCell {
    match value {
        FieldValue::Text(text) if kind == FieldKind::Bytes => bytes_of_hex(text).map_or(FieldCell::Empty, FieldCell::Bytes),
        FieldValue::Text(text) => FieldCell::Text(text.clone()),
        FieldValue::Number { value, .. } => FieldCell::F64(*value),
        FieldValue::Integer { value, .. } => FieldCell::Int((*value).into()),
        FieldValue::Flag(flag) => FieldCell::Bool(*flag),
    }
}

/// `fields` in one text, each as `name=value`; empty for none.
fn listed<'a>(fields: impl Iterator<Item = (&'a str, impl Display)>) -> FieldCell {
    let texts: Vec<String> = fields.map(|(name, value)| format!("{name}={value}")).collect();
    if texts.is_empty() {
        FieldCell::Empty
    } else {
        FieldCell::Text(texts.join(FIELDS_SEPARATOR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlacedItem;
    use std::sync::Arc;
    use sw_capture::Tick;
    use sw_describe::{Describe, ItemKind};

    /// Tells a payload by its first byte; it declares its fields or does not.
    struct Tells(Option<&'static [FieldDef]>);

    impl Describe for Tells {
        fn kind(&self) -> ItemKind {
            ItemKind { krate: "tests", path: "Told" }
        }

        fn fields(&self) -> Option<&'static [FieldDef]> {
            self.0
        }

        fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
            let first = *payload.first()?;
            let mut told = Description::new("told".to_owned(), String::new(), 0);
            told.field("first", FieldValue::Integer { value: first.into(), unit: "B".into() });
            told.field("half", FieldValue::Number { value: f64::from(first) / 2.0, unit: "V".into() });
            told.text("data", "01 A0".to_owned());
            told.text("data", "none of 1".to_owned());
            Some(told)
        }
    }

    const DEFS: &[FieldDef] = &[FieldDef::bytes("data"), FieldDef::number("half", "V"), FieldDef::flag("odd")];

    /// The names of the columns of `defs`, and the cells of an item of `payload`.
    fn read(defs: Option<&'static [FieldDef]>, payload: &[u8]) -> (Vec<String>, Vec<FieldCell>) {
        let decoder = ItemDecoder::told(Arc::new(Tells(defs)));
        let item = PlacedItem {
            start: Tick(0),
            end: Tick(0),
            nth: 0,
            lasting: None,
            flags: 0,
            payload: payload.to_vec(),
            scale: None,
        };
        let columns = decoder.fields();
        let names = columns.columns().iter().map(|column| column.name.clone()).collect();
        (names, columns.cells(&decoder.decode(&item)))
    }

    #[test]
    fn a_declared_field_has_its_column_and_any_other_is_not_lost() {
        let (names, cells) = read(Some(DEFS), &[3]);
        assert_eq!(names, ["data", "half", "odd", OTHER_FIELDS_COLUMN]);
        let others = FieldCell::Text("first=3 B; data=none of 1".to_owned());
        assert_eq!(cells, [FieldCell::Bytes(vec![0x01, 0xA0]), FieldCell::F64(1.5), FieldCell::Empty, others]);
    }

    #[test]
    fn a_type_that_declares_nothing_has_one_text() {
        let (names, cells) = read(None, &[4]);
        assert_eq!(names, [FIELDS_COLUMN]);
        assert_eq!(cells, [FieldCell::Text("first=4 B; half=2 V; data=01 A0; data=none of 1".to_owned())]);
    }

    #[test]
    fn an_item_that_does_not_decode_has_empty_fields() {
        let (names, cells) = read(Some(DEFS), &[]);
        assert_eq!(cells, vec![FieldCell::Empty; names.len()]);
    }
}
