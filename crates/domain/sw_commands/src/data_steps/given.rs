//! The tables a try gives, as a step takes them.

use super::text::said;
use core::fmt;
use eventfull_dataset::{
    Cell, Column, ColumnIndex, ColumnKind, Columns, Condition, Conditions, DatasetError, HeldTable, Role, TableSource as _, Values,
};
use std::sync::Arc;
use sw_data::steps::GoesIn;
use sw_data_api::{
    CellKindOwned, ColumnPlace, ColumnRoleOwned, ConditionOwned, ConditionSaysOwned, DataCellOwned, NewColumnOwned, NewRowOwned,
    StepsErrorOwned, TRY_CELLS_MAX, TryInputOwned, TryTableOwned,
};
use ww_si::Index;

/// The tables of a try, in the order the step takes them.
pub(super) struct Given {
    tables: Vec<GivenTable>,
    /// The cells of all of them.
    cells: u64,
}

struct GivenTable {
    /// Its place in the call.
    place: u16,
    /// Which input of the step it is.
    input: u16,
    name: String,
    table: HeldTable,
    /// The columns that go in, by their place in the call, in the order the step takes them.
    columns: Vec<(u16, ColumnIndex, u16)>,
}

/// Why a table cannot go in, in words of the app. They may repeat names the caller gave.
struct Unfit(String);

impl From<DatasetError> for Unfit {
    fn from(error: DatasetError) -> Self {
        Self(error.to_string())
    }
}

fn unfit<T>(why: impl fmt::Display) -> Result<T, Unfit> {
    Err(Unfit(why.to_string()))
}

impl Given {
    /// The tables of `inputs`.
    ///
    /// # Errors
    ///
    /// A table of the project, too many cells, or a table that is none, with its place.
    pub(super) fn new(inputs: Vec<TryInputOwned>) -> Result<Self, StepsErrorOwned> {
        let mut cells = 0_u64;
        let mut tables = Vec::new();
        for (place, input) in (0_u16..).zip(inputs) {
            let refused = |Unfit(why)| StepsErrorOwned::Table { table: Index::new(place), why: said(&why) };
            let TryTableOwned::Given { name, columns, rows, conditions } = input.table else {
                return Err(StepsErrorOwned::KeptTable);
            };
            let here = columns.len().saturating_mul(rows.len());
            cells = cells.saturating_add(u64::try_from(here).unwrap_or(u64::MAX));
            if cells > u64::from(TRY_CELLS_MAX.get()) {
                let why = format!("the tables of a try have {} cells at most: give fewer rows", TRY_CELLS_MAX.get());
                return Err(refused(Unfit(why)));
            }
            let table = held(&columns, &rows, &conditions).map_err(refused)?;
            let mut picked = Vec::new();
            for (at, column) in (0_u16..).zip(input.columns.iter()) {
                let place = table.columns().find(&column.column.0).map_err(|error| refused(error.into()))?;
                picked.push((at, place, column.need.get()));
            }
            // a step gets the columns need by need
            picked.sort_by_key(|(_, _, need)| *need);
            tables.push(GivenTable {
                place,
                input: input.input.get(),
                name: name.into_inner(),
                table,
                columns: picked,
            });
        }
        tables.sort_by_key(|table| table.input);
        Ok(Self { tables, cells })
    }

    /// How many cells they have.
    pub(super) const fn cells(&self) -> u64 {
        self.cells
    }

    /// The tables as a step takes them.
    pub(super) fn goes_in(&self) -> Vec<GoesIn<'_>> {
        self.tables.iter().map(GivenTable::goes_in).collect()
    }

    /// The column at `at` of what the step took, as the call counts them.
    pub(super) fn place(&self, at: eventfull_table_api::ColumnAt) -> ColumnPlace {
        let given = self.tables.get(usize::from(at.table));
        let column = given.and_then(|given| given.columns.get(usize::from(at.column)));
        ColumnPlace {
            table: Index::new(given.map_or(at.table, |given| given.place)),
            column: Index::new(column.map_or(at.column, |(place, _, _)| *place)),
        }
    }

    /// The table at `at` of what the step took, as the call counts them.
    pub(super) fn table(&self, at: u16) -> u16 {
        self.tables.get(usize::from(at)).map_or(at, |given| given.place)
    }
}

impl GivenTable {
    fn goes_in(&self) -> GoesIn<'_> {
        GoesIn {
            input: self.input,
            name: self.name.clone(),
            table: &self.table,
            columns: self.columns.iter().map(|(_, column, need)| (*column, *need)).collect(),
        }
    }
}

/// The table of `columns` and `rows`.
fn held(columns: &[NewColumnOwned], rows: &[NewRowOwned], conditions: &[ConditionOwned]) -> Result<HeldTable, Unfit> {
    if columns.is_empty() || rows.is_empty() {
        return unfit("it needs a column and a row at least");
    }
    let made = columns.iter().map(column).collect::<Result<Vec<_>, _>>()?;
    let mut cells: Vec<Values> = made.iter().map(|column| Values::of(&column.kind)).collect();
    for (at, row) in rows.iter().enumerate() {
        if row.cells.len() != columns.len() {
            return unfit(format_args!("row {at} has {} cells, and there are {} columns", row.cells.len(), columns.len()));
        }
        for ((values, column), cell) in cells.iter_mut().zip(&made).zip(row.cells.iter()) {
            if !is_of(cell, &column.kind) || !values.push(self::cell(cell)) {
                return unfit(format_args!(
                    "the cell in row {at} of the column {} does not hold {}",
                    column.name,
                    column.kind.holds()
                ));
            }
        }
    }
    let conditions = conditions.iter().map(condition).collect::<Result<Vec<_>, _>>()?;
    Ok(HeldTable::new(Columns::new(made)?, Conditions::new(conditions)?, cells)?)
}

fn column(new: &NewColumnOwned) -> Result<Column, Unfit> {
    let name = new.name.0.as_str();
    let made = match &new.kind {
        CellKindOwned::Number => Column::number(name, &new.unit),
        _ if !new.unit.is_empty() => return unfit(format_args!("the column {name} has a unit and holds no numbers")),
        CellKindOwned::Date => Column::new(name, ColumnKind::Date),
        CellKindOwned::Text => Column::new(name, ColumnKind::Text),
        CellKindOwned::Choice(choices) => {
            let choices: Arc<[Arc<str>]> = choices.iter().map(|choice| Arc::from(choice.as_str())).collect();
            Column::new(name, ColumnKind::Choice(choices))
        }
        CellKindOwned::Time => {
            return unfit(format_args!(
                "the column {name} holds moments of the session's timeline, which go into no step: give them as numbers"
            ));
        }
        CellKindOwned::Unknown(_) => return unfit(format_args!("the column {name} is of a kind this version does not know")),
    };
    Ok(made.role(match &new.role {
        ColumnRoleOwned::Independent => Role::Independent,
        ColumnRoleOwned::Measured => Role::Measured,
        ColumnRoleOwned::ErrorOf(of) => Role::ErrorOf(of.0.as_str().to_owned()),
        ColumnRoleOwned::Label => Role::Label,
        ColumnRoleOwned::Unknown(_) => return unfit(format_args!("the column {name} has a role this version does not know")),
    }))
}

/// Whether a column of `kind` takes `cell`: a number is finite, and a choice one of its list.
fn is_of(cell: &DataCellOwned, kind: &ColumnKind) -> bool {
    match (cell, kind) {
        (DataCellOwned::Missing, _) | (DataCellOwned::Date(_), ColumnKind::Date) | (DataCellOwned::Text(_), ColumnKind::Text) => true,
        (DataCellOwned::Number(number), ColumnKind::Number { .. }) => number.is_finite(),
        (DataCellOwned::Text(text), ColumnKind::Choice(choices)) => choices.iter().any(|choice| **choice == *text.as_str()),
        _ => false,
    }
}

fn cell(cell: &DataCellOwned) -> Cell<'_> {
    match cell {
        DataCellOwned::Number(number) => Cell::Number(*number),
        DataCellOwned::Text(text) => Cell::Text(text),
        DataCellOwned::Date(date) => Cell::Date(*date),
        // of these only a missing one gets here: `is_of` refused the others
        DataCellOwned::Missing | DataCellOwned::Time(_) | DataCellOwned::Unknown(_) => Cell::Missing,
    }
}

fn condition(given: &ConditionOwned) -> Result<Condition, Unfit> {
    match &given.says {
        ConditionSaysOwned::Number { value, unit } => Ok(Condition::number(&given.name, *value, unit)),
        ConditionSaysOwned::Text(text) => Ok(Condition::text(&given.name, text)),
        ConditionSaysOwned::Unknown(_) => unfit("a condition is of a kind this version does not know"),
    }
}
