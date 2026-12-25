//! How a text is read: what is set, and beside it what is guessed.

use super::error::{contradicts, not_guessed};
use super::roles::{Errors, correct};
use super::settings::CsvSettingsOwned;
use eventfull_reader_module::module_api::misleads;
use eventfull_reader_module::tables::{ColumnOwned, KindOwned, Role, Stored};
use eventfull_reader_module::{Refused, Result};
use sw_import_csv::{ChoicePart, Choices, ColumnChoice, ColumnIndex, Given, Kind, Sample, TimeColumn, Why, clean_names, guess_with};

/// How a text is read.
pub(super) struct Plan {
    /// The choices, ready to read with.
    pub(super) choices: Choices,
    /// The columns of the table: those kept, from the left.
    pub(super) columns: Vec<ColumnOwned>,
    /// The place in the table of each column of the file; None for one that is not kept.
    places: Vec<Option<u16>>,
    /// Why each choice was guessed; empty for one that was set.
    pub(super) why: Why,
    /// The column that says when each row was taken, where one is guessed to.
    pub(super) times: Option<TimeColumn>,
    /// What was set of the text.
    pub(super) given: Given,
}

impl Plan {
    /// Looks at the first `bytes` of a file, which are the `whole` of it or not.
    ///
    /// # Errors
    ///
    /// A text that cannot be read as a table, or a setting that contradicts the text or another setting.
    pub(super) fn new(bytes: &[u8], whole: bool, settings: &CsvSettingsOwned) -> Result<Self> {
        let given = settings.given().map_err(|(field, reason)| Refused::of::<CsvSettingsOwned>(field, reason))?;
        let sample = Sample { bytes, whole }.first_lines();
        let mut guessed = guess_with(sample, &given).map_err(|error| not_guessed(&error, &given))?;
        guessed.choices.utc_offset = settings.utc_offset;
        // what is wrong with the text comes before what is wrong with its columns
        if let Some(contradiction) = guessed.choices.contradiction().filter(|c| c.part != ChoicePart::Columns) {
            return Err(contradicts(&contradiction));
        }
        clean_names(&mut guessed.choices.columns, misleads);
        let errors = correct(&mut guessed.choices.columns, &mut guessed.why.columns, &settings.columns)?;
        if let Some(contradiction) = guessed.choices.contradiction() {
            return Err(contradicts(&contradiction));
        }
        let places = places_of(&guessed.choices.columns);
        let columns = columns_of(&guessed.choices.columns, &places, &errors);
        let is_corrected = |place: ColumnIndex| {
            let mut corrections = settings.columns.iter();
            corrections
                .any(|c| u32::from(c.column.to_index().get()) == place.get() && (c.name.is_some() || c.unit.is_some() || c.kind.is_some()))
        };
        Ok(Self {
            choices: guessed.choices,
            columns,
            places,
            why: guessed.why,
            times: guessed.times.filter(|times| !is_corrected(times.column)),
            given,
        })
    }

    /// The place in the table of a column of the file; None where it is not kept.
    pub(super) fn place(&self, column: ColumnIndex) -> Option<u16> {
        self.places.get(usize::try_from(column.get()).ok()?).copied().flatten()
    }
}

fn places_of(columns: &[ColumnChoice]) -> Vec<Option<u16>> {
    let mut places = 0..;
    columns.iter().map(|column| if column.kept { places.next() } else { None }).collect()
}

/// The columns kept as the contract has them.
///
/// Only numbers have a unit. An error without one is in the unit of its column, as `Vout (V), Vout_err` means it.
fn columns_of(columns: &[ColumnChoice], places: &[Option<u16>], errors: &Errors) -> Vec<ColumnOwned> {
    let column_of = |(at, column): (usize, &ColumnChoice)| {
        let of = errors.of(at).and_then(|of| columns.get(of).zip(places.get(of).copied().flatten()));
        let unit = match (column.kind, of) {
            (Kind::Number, Some((of, _))) if column.unit.is_empty() => of.unit.clone(),
            (Kind::Number, _) => column.unit.clone(),
            _ => String::new(),
        };
        let role = match (&column.role, of) {
            (_, Some((_, place))) => Role::ErrorOf(place),
            (sw_import_csv::Role::Independent, None) => Role::Independent,
            (sw_import_csv::Role::Label, None) => Role::Label,
            (sw_import_csv::Role::Measured | sw_import_csv::Role::ErrorOf(_), None) => Role::Measured,
        };
        let kind = match column.kind {
            Kind::Number => KindOwned::Number { stored: Stored::F64 },
            Kind::Date(_) => KindOwned::Date,
            Kind::Text => KindOwned::Text,
        };
        ColumnOwned { name: column.name.clone(), unit, role, kind }
    };
    columns.iter().enumerate().filter(|(_, column)| column.kept).map(column_of).collect()
}
