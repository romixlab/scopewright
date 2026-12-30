//! What a step says: notes, numbers in words, and cells of text.

use eventfull_step_module::api::FigureOwned;
use eventfull_step_module::tables::{CellsOwned, Measure, NoteLevel, NoteOwned, Place};
use eventfull_step_module::{Result, too_large};

/// `value` with so many decimals at most: `532`, `520.45`.
pub(crate) fn number(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

/// `measure` with its error where it has one: `1.55 ± 0.02 nm`.
pub(crate) fn with_error(measure: Measure, unit: &str, decimals: usize) -> String {
    let error = measure.error.map(|error| format!(" ± {}", number(error, decimals)));
    format!("{}{} {unit}", number(measure.value, decimals), error.unwrap_or_default())
        .trim_end()
        .to_owned()
}

/// A sentence of this `level` about all of the result.
pub(crate) fn note(level: NoteLevel, text: impl Into<String>) -> NoteOwned {
    NoteOwned { level, place: Place::All, text: text.into() }
}

/// A single number about the one table that comes out; None where there is none.
pub(crate) fn figure(name: &str, unit: &str, number: Option<Measure>) -> Option<FigureOwned> {
    let number = number.filter(|number| number.value.is_finite())?;
    Some(FigureOwned {
        name: name.to_owned(),
        unit: unit.to_owned(),
        place: Place::Table(0),
        number,
    })
}

/// The cells of numbers and of their errors, NaN where one is missing.
pub(crate) fn measures(found: &[Option<Measure>]) -> [CellsOwned; 2] {
    let values = found.iter().map(|found| found.map_or(f64::NAN, |found| found.value));
    let errors = found.iter().map(|found| found.and_then(|found| found.error).unwrap_or(f64::NAN));
    [CellsOwned::numbers(values.collect()), CellsOwned::numbers(errors.collect())]
}

/// Cells of text, missing where there is none.
///
/// # Errors
///
/// They are longer together than a block of cells can hold.
pub(crate) fn texts(texts: &[Option<String>]) -> Result<CellsOwned> {
    let cells = CellsOwned::texts(texts.iter().map(Option::as_deref));
    cells.ok_or_else(|| too_large("The texts of the result are too long."))
}

#[cfg(test)]
mod tests {
    use super::{number, with_error};
    use eventfull_step_module::tables::Measure;

    #[test]
    fn numbers_have_no_zeros_at_their_end() {
        assert_eq!(
            (number(532.0, 2), number(520.451, 2), number(500.0, 0)),
            ("532".into(), "520.45".into(), "500".into())
        );
        assert_eq!(with_error(Measure { value: 1.55, error: Some(0.02) }, "nm", 3), "1.55 ± 0.02 nm");
        assert_eq!(with_error(Measure { value: 1.5, error: None }, "", 3), "1.5");
    }
}
