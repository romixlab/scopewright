//! The columns as the window corrects them, and what is wrong with them.

use std::collections::HashMap;
use sw_data_api::{COLUMNS_MAX, ColumnNameOwned, ColumnRoleOwned, CsvColumnOwned, CsvKind};
use ww_api::prelude::MaxLen;

/// What a column is to the others. The column an error belongs to is held by its place, so it may be renamed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Independent,
    Measured,
    Label,
    /// Of this column; `None` for one that is not there.
    ErrorOf(Option<usize>),
    /// One of a later version, by its number there.
    Unknown(u32),
}

/// A column of the text, and what becomes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Column {
    pub name: String,
    pub unit: String,
    pub kind: CsvKind,
    pub role: Role,
    pub is_kept: bool,
}

/// What keeps a column out of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Problem {
    NoName,
    NameTwice,
    ErrorOfNone,
    ErrorOfItself,
    ErrorOfLeftOut,
    ErrorWithoutNumbers,
    ErrorOfNoNumbers,
    UnknownKind,
    UnknownRole,
}

impl Problem {
    /// What is wrong and what puts it right.
    pub const fn text(self) -> &'static str {
        match self {
            Self::NoName => "It has no name. Type one",
            Self::NameTwice => "Another column has this name. Change one of them",
            Self::ErrorOfNone => "It is the error of a column that is not there. Pick one",
            Self::ErrorOfItself => "It is the error of itself. Pick another column",
            Self::ErrorOfLeftOut => "It is the error of a column that is not kept. Keep that one or pick another",
            Self::ErrorWithoutNumbers => "It is an error, so it has to hold numbers. Change its kind or its role",
            Self::ErrorOfNoNumbers => "It is the error of a column that holds no numbers. Pick another",
            Self::UnknownKind => "This version does not know its kind. Pick one",
            Self::UnknownRole => "This version does not know its role. Pick one",
        }
    }
}

/// The columns of `choices`.
pub(super) fn read(choices: &[CsvColumnOwned]) -> Vec<Column> {
    let mut places = HashMap::new();
    for (at, column) in choices.iter().enumerate() {
        places.entry(column.name.as_str()).or_insert(at);
    }
    let role = |role: &ColumnRoleOwned| match role {
        ColumnRoleOwned::Independent => Role::Independent,
        ColumnRoleOwned::Measured => Role::Measured,
        ColumnRoleOwned::Label => Role::Label,
        ColumnRoleOwned::ErrorOf(of) => Role::ErrorOf(places.get(of.0.as_str()).copied()),
        ColumnRoleOwned::Unknown(role) => Role::Unknown(*role),
    };
    let column = |column: &CsvColumnOwned| Column {
        name: column.name.as_str().to_owned(),
        unit: column.unit.as_str().to_owned(),
        kind: column.kind,
        role: role(&column.role),
        is_kept: column.is_kept,
    };
    choices.iter().map(column).collect()
}

/// `columns` as the contract writes them; the error is a sentence.
pub(super) fn written(columns: &[Column]) -> Result<MaxLen<Vec<CsvColumnOwned>, COLUMNS_MAX>, String> {
    let too_long = |what: &str, error: &dyn std::fmt::Display| format!("The {what} of a column is too long: {error}");
    let mut written = Vec::with_capacity(columns.len());
    for column in columns {
        let name = |column: &Column| MaxLen::new(column.name.clone()).map_err(|error| too_long("name", &error));
        let of = |at: Option<usize>| at.and_then(|at| columns.get(at));
        let role = match column.role {
            Role::Independent => ColumnRoleOwned::Independent,
            Role::Label => ColumnRoleOwned::Label,
            Role::ErrorOf(at) => match of(at) {
                Some(of) => ColumnRoleOwned::ErrorOf(ColumnNameOwned(name(of)?)),
                // only a column that is not kept comes here with an error of nothing: its role is not read
                None => ColumnRoleOwned::Measured,
            },
            Role::Measured => ColumnRoleOwned::Measured,
            Role::Unknown(role) => ColumnRoleOwned::Unknown(role),
        };
        // of the kinds known only numbers have a unit
        let unit = if matches!(column.kind, CsvKind::Number | CsvKind::Unknown(_)) {
            column.unit.clone()
        } else {
            String::new()
        };
        written.push(CsvColumnOwned {
            name: name(column)?,
            unit: MaxLen::new(unit).map_err(|error| too_long("unit", &error))?,
            kind: column.kind,
            role,
            is_kept: column.is_kept,
        });
    }
    MaxLen::new(written).map_err(|error| format!("The text has more columns than a table takes: {error}"))
}

/// What is wrong with each of `columns`; one that is not kept is never wrong.
pub(super) fn problems(columns: &[Column]) -> Vec<Option<Problem>> {
    let mut times_named: HashMap<&str, usize> = HashMap::new();
    for column in columns.iter().filter(|column| column.is_kept) {
        *times_named.entry(column.name.as_str()).or_default() += 1;
    }
    let of_error = |at: usize, of: Option<usize>| match of.and_then(|of| columns.get(of)) {
        None => Some(Problem::ErrorOfNone),
        Some(_) if of == Some(at) => Some(Problem::ErrorOfItself),
        Some(of) if !of.is_kept => Some(Problem::ErrorOfLeftOut),
        Some(of) if of.kind != CsvKind::Number => Some(Problem::ErrorOfNoNumbers),
        Some(_) => None,
    };
    let problem = |(at, column): (usize, &Column)| match column.role {
        _ if !column.is_kept => None,
        _ if column.name.trim().is_empty() => Some(Problem::NoName),
        _ if times_named.get(column.name.as_str()).is_some_and(|times| *times > 1) => Some(Problem::NameTwice),
        _ if matches!(column.kind, CsvKind::Unknown(_)) => Some(Problem::UnknownKind),
        Role::Unknown(_) => Some(Problem::UnknownRole),
        Role::ErrorOf(_) if column.kind != CsvKind::Number => Some(Problem::ErrorWithoutNumbers),
        Role::ErrorOf(of) => of_error(at, of),
        Role::Independent | Role::Measured | Role::Label => None,
    };
    columns.iter().enumerate().map(problem).collect()
}
