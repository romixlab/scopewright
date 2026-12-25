//! The columns of the table an import makes.

use eventfull_dataset::{Column, ColumnKind, Columns, DatasetError, Role as TableRole};
use std::collections::HashMap;
use sw_import_csv::{Choices, ColumnChoice, Kind, Role};

/// The columns kept, from the left. The symbol of a unit stays as it is written, known or not.
///
/// Only numbers have a unit. An error without one is in the unit of its column, as `Vout (V), Vout_err` means it.
///
/// # Errors
///
/// Those of [Columns::new]: an error of a column without numbers, or in a unit that does not go with it.
pub(crate) fn columns_of(choices: &Choices) -> Result<Columns, DatasetError> {
    let kept = || choices.columns.iter().filter(|column| column.kept);
    let units: HashMap<_, _> = kept().map(|column| (column.name.as_str(), column.unit.as_str())).collect();
    Columns::new(kept().map(|column| column_of(column, &units)).collect())
}

fn column_of(choice: &ColumnChoice, units: &HashMap<&str, &str>) -> Column {
    let (role, unit_of) = match &choice.role {
        Role::Independent => (TableRole::Independent, None),
        Role::Measured => (TableRole::Measured, None),
        Role::Label => (TableRole::Label, None),
        Role::ErrorOf(of) => (TableRole::ErrorOf(of.clone()), units.get(of.as_str()).copied()),
    };
    let column = match choice.kind {
        Kind::Number if choice.unit.is_empty() => Column::number(&choice.name, unit_of.unwrap_or_default()),
        Kind::Number => Column::number(&choice.name, &choice.unit),
        Kind::Date(_) => Column::new(&choice.name, ColumnKind::Date),
        Kind::Text => Column::new(&choice.name, ColumnKind::Text),
    };
    column.role(role)
}
