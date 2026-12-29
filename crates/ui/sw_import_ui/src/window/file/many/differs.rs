//! Whether a file of many holds what the others do: the same tables with the same columns (DATA-15).

use super::super::words::{counted, length};
use eventfull_reader_api::{PartOwned, PartShapeOwned};
use eventfull_table_api::KindOwned;
use std::collections::BTreeMap;

/// A column as far as files are compared: its name, its unit and what its cells are. How a number is stored is no difference.
type Column = (String, String, &'static str);

/// The parts of a file as far as files are compared; `None` for one that is no table. Names of parts and counts of rows are of
/// one measurement, so they are no difference.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Shape(Vec<Option<Vec<Column>>>);

const fn kind(kind: &KindOwned) -> &'static str {
    match kind {
        KindOwned::Number { .. } => "numbers",
        KindOwned::Date => "dates",
        KindOwned::Text => "text",
        KindOwned::Choice { .. } => "choices",
        KindOwned::Unknown(_) => "an unknown kind",
    }
}

impl Shape {
    pub fn of(parts: &[PartOwned]) -> Self {
        let columns = |part: &PartOwned| match &part.shape {
            PartShapeOwned::Table { columns, .. } => {
                let columns = columns.iter().map(|column| (column.name.clone(), column.unit.clone(), kind(&column.kind)));
                Some(columns.collect())
            }
            PartShapeOwned::Grid { .. } | PartShapeOwned::Unknown(_) => None,
        };
        Self(parts.iter().map(columns).collect())
    }

    /// How it differs from the `usual` one, which the file called `of` has: a sentence without its full stop. `None` where it
    /// does not.
    pub fn differs(&self, usual: &Self, of: &str) -> Option<String> {
        if self == usual {
            return None;
        }
        let of = sw_panels::shown_name(of);
        if self.0.len() != usual.0.len() {
            let (here, there) = (counted(length(&self.0), "part"), length(&usual.0));
            return Some(format!("It holds {here}, and {of} holds {there}"));
        }
        let (at, (here, there)) = self.0.iter().zip(&usual.0).enumerate().find(|(_, (here, there))| here != there)?;
        let place = at.saturating_add(1);
        let (Some(here), Some(there)) = (here, there) else {
            return Some(format!("Part {place} is a table in only one of it and {of}"));
        };
        if here.len() != there.len() {
            let (here, there) = (counted(length(here), "column"), length(there));
            return Some(format!("Table {place} has {here}, and that of {of} has {there}"));
        }
        let (at, (here, there)) = here.iter().zip(there).enumerate().find(|(_, (here, there))| here != there)?;
        let column = at.saturating_add(1);
        Some(format!("Column {column} of table {place} is {}, and {} in {of}", named(here), named(there)))
    }
}

/// A column in words: `"gain" in dB, numbers`.
fn named((name, unit, kind): &Column) -> String {
    let name = sw_panels::shown_name(name);
    if unit.trim().is_empty() {
        format!("\"{name}\", {kind}")
    } else {
        format!("\"{name}\" in {}, {kind}", sw_panels::shown_name(unit))
    }
}

/// The place in `shapes` of the first file that holds what most hold: the others are compared with it.
pub(super) fn usual<'a>(shapes: impl Iterator<Item = (usize, &'a Shape)>) -> Option<(usize, &'a Shape)> {
    let mut found: BTreeMap<&Shape, (usize, usize)> = BTreeMap::new();
    for (at, shape) in shapes {
        found.entry(shape).or_insert((at, 0)).1 += 1;
    }
    // the first of those that as many have
    let most = found.into_iter().max_by_key(|(_, (at, times))| (*times, core::cmp::Reverse(*at)));
    most.map(|(shape, (at, _))| (at, shape))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_table_api::{ColumnOwned, Role, Stored};

    fn table(columns: &[(&str, &str)], rows: u64) -> PartOwned {
        let column = |(name, unit): &(&str, &str)| ColumnOwned {
            name: (*name).to_owned(),
            unit: (*unit).to_owned(),
            role: Role::Measured,
            kind: KindOwned::Number { stored: Stored::F32 },
        };
        PartOwned {
            name: format!("of {rows} rows"),
            conditions: Vec::new(),
            shape: PartShapeOwned::Table { columns: columns.iter().map(column).collect(), rows: Some(rows) },
        }
    }

    #[test]
    fn files_differ_by_their_columns_and_not_by_their_rows() {
        let usual = Shape::of(&[table(&[("shift", "1/cm"), ("counts", "")], 3)]);
        let longer = Shape::of(&[table(&[("shift", "1/cm"), ("counts", "")], 9)]);
        assert_eq!(longer.differs(&usual, "a.txt"), None);
        let unit = Shape::of(&[table(&[("shift", "nm"), ("counts", "")], 3)]);
        let says = "Column 1 of table 1 is \"shift\" in nm, numbers, and \"shift\" in 1/cm, numbers in a.txt";
        assert_eq!(unit.differs(&usual, "a.txt").as_deref(), Some(says));
        let fewer = Shape::of(&[table(&[("shift", "1/cm")], 3)]);
        assert_eq!(fewer.differs(&usual, "a.txt").as_deref(), Some("Table 1 has 1 column, and that of a.txt has 2"));
        let none = Shape::of(&[]);
        assert_eq!(none.differs(&usual, "a.txt").as_deref(), Some("It holds 0 parts, and a.txt holds 1"));
    }

    #[test]
    fn the_usual_shape_is_that_of_most_files() {
        let (odd, even) = (Shape::of(&[table(&[("a", "")], 1)]), Shape::of(&[table(&[("b", "")], 1)]));
        let at = |shapes: &[&Shape]| usual(shapes.iter().copied().enumerate()).map(|(at, _)| at);
        assert_eq!(at(&[&odd, &even, &even]), Some(1));
        assert_eq!(at(&[&odd, &even]), Some(0), "the first of as many");
        assert_eq!(at(&[]), None);
    }
}
