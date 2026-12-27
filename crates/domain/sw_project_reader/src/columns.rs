//! Typed columns of one length: what events and tables come as.

use crate::ProjectError;
use std::sync::Arc;
use sw_reader::{ColumnKind, FieldCell, FieldColumn};
use ww_si::Bytes;

/// Most bytes of texts and bytes one read gives, all its columns together: an Arrow column of texts counts them in 31
/// bits.
pub const CELLS_SIZE_MAX: Bytes<u64> = Bytes::new(1 << 30);

/// Columns of as many rows each, their names unlike each other.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns {
    rows: usize,
    all: Vec<Column>,
}

/// One column.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// Its name.
    pub name: String,
    /// The symbol of the unit of its numbers; empty for none.
    pub unit: String,
    /// What it is, as its type says; empty where that says nothing.
    pub about: String,
    /// Its cells.
    pub values: Values,
}

/// The cells of a [Column], none for one that is missing.
#[derive(Clone, Debug, PartialEq)]
pub enum Values {
    /// Yes or no.
    Bool(Vec<Option<bool>>),
    /// Whole numbers that fit 64 bits with a sign.
    I64(Vec<Option<i64>>),
    /// Whole numbers from 0 on that fit 64 bits.
    U64(Vec<Option<u64>>),
    /// Floats of 32 bits.
    F32(Vec<Option<f32>>),
    /// Floats of 64 bits.
    F64(Vec<Option<f64>>),
    /// Texts, and whole numbers of more than 64 bits, by their digits.
    Text(Vec<Option<Arc<str>>>),
    /// Bytes.
    Bytes(Vec<Option<Vec<u8>>>),
    /// Nanoseconds that passed.
    Duration(Vec<Option<i64>>),
    /// Moments: nanoseconds since 1970 in UTC.
    Moment(Vec<Option<i64>>),
}

/// `$each` with `$cells` the cells of `$values`, of any kind.
macro_rules! of_any {
    ($values:expr, $cells:ident => $each:expr) => {
        match $values {
            Values::Bool($cells) => $each,
            Values::I64($cells) | Values::Duration($cells) | Values::Moment($cells) => $each,
            Values::U64($cells) => $each,
            Values::F32($cells) => $each,
            Values::F64($cells) => $each,
            Values::Text($cells) => $each,
            Values::Bytes($cells) => $each,
        }
    };
}

impl Values {
    /// How many cells there are.
    pub fn len(&self) -> usize {
        of_any!(self, cells => cells.len())
    }

    /// Whether there is no cell.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many cells are missing.
    pub fn missing(&self) -> usize {
        of_any!(self, cells => cells.iter().filter(|cell| cell.is_none()).count())
    }
}

impl Columns {
    /// `all`, a name that came before told apart by a number after it.
    ///
    /// # Errors
    ///
    /// [ProjectError::Damaged] when they do not have `rows` cells each.
    pub(crate) fn new(rows: usize, mut all: Vec<Column>) -> Result<Self, ProjectError> {
        let mut taken = std::collections::BTreeSet::new();
        for column in &mut all {
            if column.values.len() != rows {
                let (name, cells) = (&column.name, column.values.len());
                return Err(ProjectError::Damaged(format!("the column {name:?} has {cells} cells for {rows} rows")));
            }
            let mut nth = 2_usize;
            let told = column.name.clone();
            while !taken.insert(column.name.clone()) {
                column.name = format!("{told} {nth}");
                nth += 1;
            }
        }
        Ok(Self { rows, all })
    }

    /// How many rows there are.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The columns, in order.
    pub fn all(&self) -> &[Column] {
        &self.all
    }

    /// The column named `name`.
    pub fn get(&self, name: &str) -> Option<&Column> {
        self.all.iter().find(|column| column.name == name)
    }
}

/// Counts the bytes of the texts and bytes of a read.
#[derive(Debug, Default)]
pub(crate) struct Room {
    taken: Bytes<u64>,
}

impl Room {
    /// Takes a text or bytes of `len` more.
    ///
    /// # Errors
    ///
    /// [ProjectError::TooMuch] past [CELLS_SIZE_MAX].
    pub(crate) fn take(&mut self, len: usize) -> Result<(), ProjectError> {
        self.taken = self.taken.saturating_add(Bytes::new(len as u64));
        if self.taken > CELLS_SIZE_MAX {
            return Err(ProjectError::TooMuch { what: "bytes of texts", max: CELLS_SIZE_MAX.get() });
        }
        Ok(())
    }
}

/// The column of a field, filled item by item.
#[derive(Debug)]
pub(crate) struct FieldCells {
    of: FieldColumn,
    values: Values,
}

impl FieldCells {
    pub(crate) fn new(of: FieldColumn) -> Self {
        let values = match of.kind {
            ColumnKind::Bool => Values::Bool(Vec::new()),
            ColumnKind::Int { min, max } if i64::try_from(min).is_ok() && i64::try_from(max).is_ok() => Values::I64(Vec::new()),
            ColumnKind::Int { min, max } if u64::try_from(min).is_ok() && u64::try_from(max).is_ok() => Values::U64(Vec::new()),
            ColumnKind::F32 => Values::F32(Vec::new()),
            ColumnKind::F64 => Values::F64(Vec::new()),
            // past 64 bits by its digits: no array has such numbers
            ColumnKind::Int { .. } | ColumnKind::Text => Values::Text(Vec::new()),
            ColumnKind::Bytes => Values::Bytes(Vec::new()),
        };
        Self { of, values }
    }

    /// Adds `cell`.
    ///
    /// # Errors
    ///
    /// [ProjectError::Damaged] for a cell that is not of the column's type, [ProjectError::TooMuch] as [Room::take].
    pub(crate) fn push(&mut self, cell: FieldCell, room: &mut Room) -> Result<(), ProjectError> {
        if let FieldCell::Int(value) = cell {
            return self.push_whole(value, room);
        }
        room.take(bytes_of(&cell))?;
        match (&mut self.values, cell) {
            (values, FieldCell::Empty) => of_any!(values, cells => cells.push(None)),
            (Values::Bool(cells), FieldCell::Bool(value)) => cells.push(Some(value)),
            (Values::F32(cells), FieldCell::F32(value)) => cells.push(Some(value)),
            (Values::F64(cells), FieldCell::F64(value)) => cells.push(Some(value)),
            (Values::Text(cells), FieldCell::Text(text)) => cells.push(Some(text.into())),
            (Values::Bytes(cells), FieldCell::Bytes(bytes)) => cells.push(Some(bytes)),
            _ => return Err(wrong(&self.of)),
        }
        Ok(())
    }

    /// Adds the whole number `value`: as a number of the column's width, or by its digits.
    fn push_whole(&mut self, value: i128, room: &mut Room) -> Result<(), ProjectError> {
        let is_held = match &mut self.values {
            Values::I64(cells) => push_fitting(cells, value),
            Values::U64(cells) => push_fitting(cells, value),
            Values::Text(cells) => {
                let digits = value.to_string();
                room.take(digits.len())?;
                cells.push(Some(digits.into()));
                true
            }
            _ => false,
        };
        is_held.then_some(()).ok_or_else(|| wrong(&self.of))
    }

    /// The column, named `name`.
    pub(crate) fn finish(self, name: String) -> Column {
        Column {
            name,
            unit: self.of.unit,
            about: self.of.about,
            values: self.values,
        }
    }

    /// The name of its field.
    pub(crate) fn name(&self) -> &str {
        &self.of.name
    }
}

/// Adds `value` to `cells`; false when it does not fit their type.
fn push_fitting<T: TryFrom<i128>>(cells: &mut Vec<Option<T>>, value: i128) -> bool {
    T::try_from(value).map(|value| cells.push(Some(value))).is_ok()
}

/// How many bytes `cell` holds of those [Room] counts.
fn bytes_of(cell: &FieldCell) -> usize {
    match cell {
        FieldCell::Text(text) => text.len(),
        FieldCell::Bytes(bytes) => bytes.len(),
        _ => 0,
    }
}

/// The error of a cell of the field `of` that is not of its type.
fn wrong(of: &FieldColumn) -> ProjectError {
    ProjectError::Damaged(format!("an event has a value in the field {:?} that its type does not have", of.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(kind: ColumnKind) -> FieldCells {
        FieldCells::new(FieldColumn { name: "n".into(), unit: "V".into(), about: String::new(), kind })
    }

    fn filled(kind: ColumnKind, cells: Vec<FieldCell>) -> Result<Values, ProjectError> {
        let (mut column, mut room) = (field(kind), Room::default());
        for cell in cells {
            column.push(cell, &mut room)?;
        }
        Ok(column.finish("n".into()).values)
    }

    #[test]
    fn whole_numbers_take_the_type_that_holds_them() {
        let of = |min, max| filled(ColumnKind::Int { min, max }, vec![FieldCell::Int(1), FieldCell::Empty]).expect("they fit");
        assert_eq!(of(-5, 5), Values::I64(vec![Some(1), None]));
        assert_eq!(of(0, u64::MAX.into()), Values::U64(vec![Some(1), None]));
        assert_eq!(of(0, i128::MAX), Values::Text(vec![Some("1".into()), None]));
    }

    #[test]
    fn a_cell_of_another_type_is_damage() {
        let past = filled(ColumnKind::Int { min: 0, max: 9 }, vec![FieldCell::Int(i128::MAX)]);
        assert!(matches!(past, Err(ProjectError::Damaged(_))), "{past:?}");
        let text = filled(ColumnKind::Bool, vec![FieldCell::Text("yes".into())]);
        assert!(matches!(text, Err(ProjectError::Damaged(_))), "{text:?}");
    }

    #[test]
    fn columns_of_one_name_are_told_apart_and_short_ones_refused() {
        let column = |name: &str, cells: usize| Column {
            name: name.into(),
            unit: String::new(),
            about: String::new(),
            values: Values::I64(vec![None; cells]),
        };
        let columns = Columns::new(2, vec![column("a", 2), column("a", 2), column("a 2", 2)]).expect("as long as each other");
        let names: Vec<&str> = columns.all().iter().map(|column| column.name.as_str()).collect();
        assert_eq!(names, ["a", "a 2", "a 2 2"]);
        assert_eq!(columns.get("a 2").map(|column| column.values.missing()), Some(2));
        assert!(Columns::new(2, vec![column("a", 1)]).is_err());
    }
}
