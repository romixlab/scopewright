//! The corrections of columns, and which column each error belongs to.

use super::settings::{CsvColumnOwned, CsvRoleOwned, kind_in, of_column};
use eventfull_reader_module::Refused;
use eventfull_reader_module::tables::is_text;
use std::collections::HashMap;
use sw_import_csv::{ColumnChoice, ColumnWhy, Kind, NAME_BYTES_MAX, Reason, Role, UNIT_BYTES_MAX};

/// The place of the column each error belongs to, by the place of the error; so a column may be renamed.
pub(super) struct Errors(Vec<Option<usize>>);

impl Errors {
    /// Those the guess found.
    fn guessed(columns: &[ColumnChoice]) -> Self {
        let places = places_by_name(columns);
        let of = |column: &ColumnChoice| match &column.role {
            Role::ErrorOf(of) => places.get(of.as_str()).copied(),
            _ => None,
        };
        Self(columns.iter().map(of).collect())
    }

    /// The column that the one at `at` is an error of.
    pub(super) fn of(&self, at: usize) -> Option<usize> {
        self.0.get(at).copied().flatten()
    }

    fn set(&mut self, at: usize, of: Option<usize>) {
        if let Some(error) = self.0.get_mut(at) {
            *error = of;
        }
    }

    /// Whether any error belongs to the column at `at`.
    fn has(&self, at: usize) -> bool {
        self.0.contains(&Some(at))
    }
}

/// The places of the columns kept.
fn places_by_name(columns: &[ColumnChoice]) -> HashMap<&str, usize> {
    let kept = columns.iter().enumerate().filter(|(_, column)| column.kept);
    kept.map(|(at, column)| (column.name.as_str(), at)).collect()
}

/// Corrects the guessed `columns`. What was corrected loses its reason in `why`.
///
/// An error that is guessed follows the corrections: it keeps its column under another name, and is measured by itself
/// where that column is no longer one it can belong to.
///
/// # Errors
///
/// The first correction that cannot be made, by its place in the list.
pub(super) fn correct(columns: &mut [ColumnChoice], why: &mut [ColumnWhy], corrections: &[CsvColumnOwned]) -> Result<Errors, Refused> {
    let mut guessed = Errors::guessed(columns);
    correct_each(columns, why, &mut guessed, corrections)?;
    let given = given_errors(columns, corrections)?;
    let errors = merged(columns, why, &guessed, &given);
    name_roles(columns, &errors);
    Ok(errors)
}

/// Makes each correction. A role that is set replaces the guessed one.
fn correct_each(
    columns: &mut [ColumnChoice],
    why: &mut [ColumnWhy],
    guessed: &mut Errors,
    corrections: &[CsvColumnOwned],
) -> Result<(), Refused> {
    let count = columns.len();
    for (at, correction) in corrections.iter().enumerate() {
        let place = place_of(correction);
        let (Some(column), Some(why)) = (columns.get_mut(place), why.get_mut(place)) else {
            return Err(of_column(at, "column", format!("The file has {count} columns.")));
        };
        correct_one(column, why, (at, correction))?;
        if correction.role.is_some() {
            guessed.set(place, None);
        }
    }
    Ok(())
}

/// The errors that were set, and beside them the guessed ones that still fit. A guess that does not loses its reason.
fn merged(columns: &[ColumnChoice], why: &mut [ColumnWhy], guessed: &Errors, given: &Errors) -> Errors {
    let count = columns.len();
    let mut errors = Errors(vec![None; count]);
    for at in 0..count {
        let guess = guessed
            .of(at)
            .filter(|of| given.of(*of).is_none() && !given.has(at) && misfit(columns, at, *of).is_none());
        errors.set(at, given.of(at).or(guess));
        if guessed.of(at).is_some()
            && guess.is_none()
            && let Some(why) = why.get_mut(at)
        {
            why.role = Reason::default();
        }
    }
    errors
}

/// Gives each error the name its column has now.
fn name_roles(columns: &mut [ColumnChoice], errors: &Errors) {
    let count = columns.len();
    let roles: Vec<_> = (0..count)
        .map(|at| errors.of(at).and_then(|of| Some(Role::ErrorOf(columns.get(of)?.name.clone()))))
        .collect();
    for (column, role) in columns.iter_mut().zip(roles) {
        match role {
            Some(role) => column.role = role,
            None if matches!(column.role, Role::ErrorOf(_)) => column.role = Role::Measured,
            None => {}
        }
    }
}

fn place_of(correction: &CsvColumnOwned) -> usize {
    usize::from(correction.column.to_index().get())
}

fn correct_one(column: &mut ColumnChoice, why: &mut ColumnWhy, (at, correction): (usize, &CsvColumnOwned)) -> Result<(), Refused> {
    if let Some(name) = &correction.name {
        if !is_text(name, NAME_BYTES_MAX) {
            let reason = format!("A name has 1 to {NAME_BYTES_MAX} bytes and no character that cannot be seen.");
            return Err(of_column(at, "name", reason));
        }
        column.name.clone_from(name);
    }
    if let Some(unit) = &correction.unit {
        if !unit.is_empty() && !is_text(unit, UNIT_BYTES_MAX) {
            let reason = format!("A unit has {UNIT_BYTES_MAX} bytes at most and no character that cannot be seen.");
            return Err(of_column(at, "unit", reason));
        }
        column.unit.clone_from(unit);
    }
    if let Some(kind) = correction.kind.and_then(kind_in) {
        column.kind = kind;
        why.kind = Reason::default();
    }
    if let Some(role) = &correction.role {
        // the column of an error is found once every name is corrected
        column.role = match role {
            CsvRoleOwned::Independent => Role::Independent,
            CsvRoleOwned::Label => Role::Label,
            CsvRoleOwned::Measured | CsvRoleOwned::ErrorOf(_) | CsvRoleOwned::Unknown(_) => Role::Measured,
        };
        why.role = Reason::default();
    }
    column.kept = correction.kept.unwrap_or(column.kept);
    Ok(())
}

/// The errors that were set. The roles of columns that are not kept are not read.
fn given_errors(columns: &[ColumnChoice], corrections: &[CsvColumnOwned]) -> Result<Errors, Refused> {
    let places = places_by_name(columns);
    let mut errors = Errors(vec![None; columns.len()]);
    let given = || {
        corrections.iter().enumerate().filter_map(|(at, correction)| match &correction.role {
            Some(CsvRoleOwned::ErrorOf(name)) => Some((at, place_of(correction), name)),
            _ => None,
        })
    };
    for (at, place, name) in given().filter(|(_, place, _)| columns.get(*place).is_some_and(|column| column.kept)) {
        let Some(of) = places.get(name.as_str()).copied().filter(|of| *of != place) else {
            return Err(of_column(at, "role", format!("No other column of the table is named {name:?}.")));
        };
        if let Some(reason) = misfit(columns, place, of) {
            return Err(of_column(at, "role", reason));
        }
        errors.set(place, Some(of));
    }
    // once all are known: an error of an error says nothing
    for (at, place, name) in given() {
        if errors.of(place).is_some_and(|of| errors.of(of).is_some()) {
            return Err(of_column(at, "role", format!("The column {name:?} is an error itself.")));
        }
    }
    Ok(errors)
}

/// Why the column at `at` cannot be an error of the one at `of`; None where it can.
fn misfit(columns: &[ColumnChoice], at: usize, of: usize) -> Option<String> {
    let (error, values) = columns.get(at).zip(columns.get(of))?;
    if !error.kept || !values.kept {
        return Some("An error and its column are both in the table.".to_owned());
    }
    if error.kind != Kind::Number || values.kind != Kind::Number {
        return Some("An error and its column both hold numbers.".to_owned());
    }
    if !error.unit.is_empty() && error.unit != values.unit {
        return Some(format!("The error is in {:?}, and its column in {:?}.", error.unit, values.unit));
    }
    None
}
