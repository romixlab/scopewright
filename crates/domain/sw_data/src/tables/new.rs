//! What a call says of a new table or grid, as `eventfull_dataset` takes it.

use super::{data_error, refused};
use crate::names::is_unseen;
use crate::tables::error::cell_error;
use eventfull_core::ClockKey;
use eventfull_dataset::{Axis, Cell, Column, ColumnKind, Columns, Condition, Conditions, DatasetError, Date, Quantity, Role, Unit, Values};
use eventfull_time::Tick;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_data_api::{
    AxisPlacesOwned, CellKindOwned, ColumnRoleOwned, ConditionOwned, ConditionSaysOwned, DataCellOwned, DataError, NewAxisOwned,
    NewCellsOwned, NewColumnOwned, NewRowOwned, QuantityOwned, TableError,
};
use ww_si::{Bytes, Index};

/// The columns `new`, their times on `session`, the clock of the session's timeline.
pub(super) fn columns(new: &[NewColumnOwned], session: ClockKey) -> Result<Columns, DataError> {
    let mut names = BTreeSet::new();
    let mut columns = Vec::with_capacity(new.len());
    for (at, asked) in new.iter().enumerate() {
        let wrong = || refused(TableError::Column { column: place(at) });
        let name = asked.name.0.as_str();
        let column = alone(asked, session).ok_or_else(wrong)?;
        if !names.insert(name) {
            return Err(wrong());
        }
        let role = match &asked.role {
            ColumnRoleOwned::Independent => Role::Independent,
            ColumnRoleOwned::Measured => Role::Measured,
            ColumnRoleOwned::ErrorOf(of) if of.0 != asked.name.0 && new.iter().any(|other| other.name == *of) => {
                Role::ErrorOf(of.0.as_str().to_owned())
            }
            ColumnRoleOwned::Label => Role::Label,
            ColumnRoleOwned::ErrorOf(_) | ColumnRoleOwned::Unknown(_) => return Err(wrong()),
        };
        columns.push(column.role(role));
    }
    Columns::new(columns).map_err(|_why| refused(TableError::Column { column: Index::new(0) }))
}

/// The column `asked` without its role; `None` where its own name, unit or choices are refused.
fn alone(asked: &NewColumnOwned, session: ClockKey) -> Option<Column> {
    let name = asked.name.0.as_str();
    if name.contains(is_unseen) || asked.unit.contains(is_unseen) {
        return None;
    }
    let column = Column {
        unit: Unit::from(asked.unit.as_str()),
        ..Column::new(name, kind(&asked.kind, session)?)
    };
    Columns::new(vec![column.clone()]).is_ok().then_some(column)
}

fn kind(asked: &CellKindOwned, session: ClockKey) -> Option<ColumnKind> {
    Some(match asked {
        CellKindOwned::Number => Column::number("numbers", "").kind,
        CellKindOwned::Date => ColumnKind::Date,
        CellKindOwned::Time => ColumnKind::Time(session),
        CellKindOwned::Text => ColumnKind::Text,
        CellKindOwned::Choice(choices) => ColumnKind::Choice(choices.iter().map(|choice| Arc::from(choice.as_str())).collect()),
        CellKindOwned::Unknown(_) => return None,
    })
}

/// The conditions `new`.
pub fn conditions(new: &[ConditionOwned]) -> Result<Conditions, DataError> {
    let condition = |new: &ConditionOwned| match &new.says {
        ConditionSaysOwned::Number { value, unit } => Ok(Condition::number(&new.name, *value, unit)),
        ConditionSaysOwned::Text(text) => Ok(Condition::text(&new.name, text)),
        ConditionSaysOwned::Unknown(_) => Err(refused(TableError::Condition)),
    };
    if new.iter().any(|new| new.name.contains(is_unseen)) {
        return Err(refused(TableError::Condition));
    }
    let conditions = new.iter().map(condition).collect::<Result<Vec<_>, _>>()?;
    Conditions::new(conditions).map_err(|_why| refused(TableError::Condition))
}

/// The axes `new`, their names unlike each other.
pub(super) fn axes(new: &[NewAxisOwned]) -> Result<Vec<Axis>, DataError> {
    let axis = |new: &NewAxisOwned| {
        if new.name.contains(is_unseen) || new.unit.contains(is_unseen) {
            return Err(refused(TableError::Axis));
        }
        let made = match &new.places {
            AxisPlacesOwned::Regular { first, step, count } => Axis::regular(&new.name, &new.unit, *first, *step, count.get()),
            AxisPlacesOwned::Listed(places) => Axis::listed(&new.name, &new.unit, places),
            AxisPlacesOwned::Unknown(_) => return Err(refused(TableError::Axis)),
        };
        made.map_err(|_why| refused(TableError::Axis))
    };
    let axes = new.iter().map(axis).collect::<Result<Vec<_>, _>>()?;
    let names: BTreeSet<&str> = axes.iter().map(Axis::name).collect();
    if axes.is_empty() || names.len() < axes.len() {
        return Err(refused(TableError::Axis));
    }
    Ok(axes)
}

pub(super) fn quantity(new: &QuantityOwned) -> Quantity {
    Quantity {
        name: new.name.as_str().to_owned(),
        unit: Unit::from(new.unit.as_str()),
    }
}

/// The cells of `rows`, column by column.
pub(super) fn cells(columns: &Columns, rows: &[NewRowOwned]) -> Result<Vec<Values>, DataError> {
    let choices: Vec<Option<BTreeSet<&str>>> = columns.iter().map(|column| choices(&column.kind)).collect();
    let mut values: Vec<Values> = columns.iter().map(|column| Values::of(&column.kind)).collect();
    for (at, row) in rows.iter().enumerate() {
        let wrong = |cell: usize| refused(TableError::Cell { row: place(at), cell: place(cell) });
        if row.cells.len() != columns.len() {
            return Err(wrong(row.cells.len().min(columns.len())));
        }
        for (cell_at, ((cell, values), choices)) in row.cells.iter().zip(&mut values).zip(&choices).enumerate() {
            let cell = cell_of(cell).ok_or_else(|| wrong(cell_at))?;
            let is_listed = match (choices, cell) {
                (Some(choices), Cell::Text(text)) => choices.contains(text),
                _ => true,
            };
            if !is_listed || !values.push(cell) {
                return Err(wrong(cell_at));
            }
        }
    }
    Ok(values)
}

/// The texts a column of `kind` takes, where it has a list of them.
fn choices(kind: &ColumnKind) -> Option<BTreeSet<&str>> {
    match kind {
        ColumnKind::Choice(choices) => Some(choices.iter().map(|choice| &**choice).collect()),
        _ => None,
    }
}

/// The bytes `new` takes about, for the question whether there is room: 8 a cell, and its text.
#[must_use]
pub fn size(new: &NewCellsOwned) -> Bytes<u64> {
    let cell = |cell: &DataCellOwned| match cell {
        DataCellOwned::Text(text) => 8 + text.len() as u64,
        _ => 8,
    };
    Bytes::new(match new {
        NewCellsOwned::Rows(rows) => rows.iter().flat_map(|row| row.cells.iter()).map(cell).sum(),
        NewCellsOwned::Numbers(cells) => 8 * cells.len() as u64,
        NewCellsOwned::Unknown(_) => 0,
    })
}

fn cell_of(cell: &DataCellOwned) -> Option<Cell<'_>> {
    Some(match cell {
        DataCellOwned::Missing => Cell::Missing,
        // a missing cell is said as one, never as a number that is none
        DataCellOwned::Number(value) if value.is_nan() => return None,
        DataCellOwned::Number(value) => Cell::Number(*value),
        DataCellOwned::Text(text) => Cell::Text(text),
        DataCellOwned::Date(date) => Cell::Date(Date::from_raw(date.raw())),
        DataCellOwned::Time(time) => Cell::Time(Tick(time.raw())),
        DataCellOwned::Unknown(_) => return None,
    })
}

/// Why rows were refused that begin at row `first` of the table: the cell of the call where it is one.
pub(super) fn append_error(error: &DatasetError, columns: &Columns, first: u64) -> DataError {
    cell_error(error, columns, first).unwrap_or_else(|| data_error(error))
}

/// Place `at` of a call: a call never has as many as `u32` holds.
pub(crate) fn place<T>(at: usize) -> Index<T, u32> {
    Index::new(u32::try_from(at).unwrap_or(u32::MAX))
}
