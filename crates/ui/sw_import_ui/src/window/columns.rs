//! The columns as the window corrects them, and what is wrong with them.

use eventfull_dataset::Unit;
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
    ErrorInOtherUnit,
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
            Self::ErrorInOtherUnit => "Its unit does not go with that of the column it is the error of. Change one of them",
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
    let written = columns.iter().map(|column| {
        // of the kinds known only numbers have a unit
        let has_unit = matches!(column.kind, CsvKind::Number | CsvKind::Unknown(_));
        Ok(CsvColumnOwned {
            name: bounded(&column.name, "name")?,
            unit: bounded(if has_unit { &column.unit } else { "" }, "unit")?,
            kind: column.kind,
            role: role_written(columns, column.role)?,
            is_kept: column.is_kept,
        })
    });
    let written = written.collect::<Result<Vec<_>, String>>()?;
    MaxLen::new(written).map_err(|error| format!("The text has more columns than a table takes: {error}"))
}

/// `text`, the `what` of a column, as the contract bounds it.
fn bounded<const MAX: usize>(text: &str, what: &str) -> Result<MaxLen<String, MAX>, String> {
    MaxLen::new(text.to_owned()).map_err(|error| format!("The {what} of a column is too long: {error}"))
}

/// `role` of one of `columns` as the contract writes it.
fn role_written(columns: &[Column], role: Role) -> Result<ColumnRoleOwned, String> {
    Ok(match role {
        Role::Independent => ColumnRoleOwned::Independent,
        Role::Measured => ColumnRoleOwned::Measured,
        Role::Label => ColumnRoleOwned::Label,
        Role::Unknown(role) => ColumnRoleOwned::Unknown(role),
        Role::ErrorOf(at) => match at.and_then(|at| columns.get(at)) {
            Some(of) => ColumnRoleOwned::ErrorOf(ColumnNameOwned(bounded(&of.name, "name")?)),
            // only a column that is not kept comes here with an error of nothing: its role is not read
            None => ColumnRoleOwned::Measured,
        },
    })
}

/// What is wrong with each of `columns`; one that is not kept is never wrong.
pub(super) fn problems(columns: &[Column]) -> Vec<Option<Problem>> {
    let mut times_named: HashMap<&str, usize> = HashMap::new();
    for column in columns.iter().filter(|column| column.is_kept) {
        *times_named.entry(column.name.as_str()).or_default() += 1;
    }
    let problem = |(at, column): (usize, &Column)| {
        let is_twice = times_named.get(column.name.as_str()).is_some_and(|times| *times > 1);
        let problem = || name_problem(column, is_twice).or_else(|| role_problem(columns, (at, column)));
        column.is_kept.then(problem).flatten()
    };
    columns.iter().enumerate().map(problem).collect()
}

fn name_problem(column: &Column, is_twice: bool) -> Option<Problem> {
    if column.name.trim().is_empty() {
        Some(Problem::NoName)
    } else {
        is_twice.then_some(Problem::NameTwice)
    }
}

/// What is wrong with the kind and the role of `column`, which is at `at` of `columns`.
fn role_problem(columns: &[Column], (at, column): (usize, &Column)) -> Option<Problem> {
    match column.role {
        _ if matches!(column.kind, CsvKind::Unknown(_)) => Some(Problem::UnknownKind),
        Role::Unknown(_) => Some(Problem::UnknownRole),
        Role::ErrorOf(_) if column.kind != CsvKind::Number => Some(Problem::ErrorWithoutNumbers),
        Role::ErrorOf(of) => error_problem(columns, (at, column), of),
        Role::Independent | Role::Measured | Role::Label => None,
    }
}

/// What keeps `column`, which is at `at` of `columns`, from being the error of the one at `of`.
fn error_problem(columns: &[Column], (at, column): (usize, &Column), of: Option<usize>) -> Option<Problem> {
    match of.and_then(|of| columns.get(of)) {
        None => Some(Problem::ErrorOfNone),
        Some(_) if of == Some(at) => Some(Problem::ErrorOfItself),
        Some(of) if !of.is_kept => Some(Problem::ErrorOfLeftOut),
        Some(of) if of.kind != CsvKind::Number => Some(Problem::ErrorOfNoNumbers),
        Some(of) => {
            let factor = Unit::from(column.unit.as_str()).factor_to(&Unit::from(of.unit.as_str()));
            factor.is_none().then_some(Problem::ErrorInOtherUnit)
        }
    }
}
