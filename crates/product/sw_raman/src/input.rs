//! The tables that go in: a row for each band, or an axis.

use eventfull_step_module::api::{InputInfoOwned, NeedOwned, OutputColumnOwned, Relation, RequestOwned, RoleNeeded, StepInfoOwned};
use eventfull_step_module::tables::{ColumnAt, ColumnOwned, KindOwned, Measure, Place, Role, Stored};
use eventfull_step_module::{Desk, Result, column, need, unfit};

/// The column of places, the first need of each step.
pub(crate) const PLACE: ColumnAt = ColumnAt { table: 0, column: 0 };
/// The unit of a Raman shift, as the steps write it.
pub(crate) const SHIFT: &str = "1/cm";
/// The unit of a wavelength and of a length.
pub(crate) const NANOMETRES: &str = "nm";
/// How a unit of shifts is written elsewhere.
const SHIFTS: [&str; 5] = [SHIFT, "cm⁻¹", "cm^-1", "cm-1", "/cm"];
/// The most bands of a table. A table with more rows is a spectrum, not its bands.
const BANDS_MAX: u64 = 1024;

/// Whether `unit` is that of a Raman shift.
pub(crate) fn is_shift(unit: &str) -> bool {
    SHIFTS.contains(&unit)
}

/// The places of bands, as the first need.
pub(crate) fn places() -> NeedOwned {
    need("Place", RoleNeeded::Independent)
}

/// A need that a table may lack.
pub(crate) fn optional(label: &str, role: RoleNeeded) -> NeedOwned {
    NeedOwned { columns_min: 0, ..need(label, role) }
}

/// Refuses places that are no Raman shifts.
///
/// # Errors
///
/// Their unit is another.
pub(crate) fn shifts(request: &RequestOwned) -> Result<&ColumnOwned> {
    let places = column(request, PLACE)?;
    if is_shift(&places.unit) {
        return Ok(places);
    }
    let unit = if places.unit.is_empty() { "no unit" } else { places.unit.as_str() };
    let why = format!("The places are in {unit}, and this step takes Raman shifts in {SHIFT}. Turn wavelengths into shifts first.");
    Err(unfit(Place::Column(PLACE), why))
}

/// Refuses a column of errors at `errors` that is known to be the error of another column than that at `values`; both are
/// places in the needs.
///
/// # Errors
///
/// It is that of another column.
pub(crate) fn error_of(request: &RequestOwned, errors: u16, values: u16) -> Result<()> {
    let columns = request.tables.first().map_or(&[][..], |table| &table.columns[..]);
    let at = |need: u16| (0_u16..).zip(columns).find(|(_, column)| column.need == need);
    let (Some((place, errors)), Some((of, _))) = (at(errors), at(values)) else {
        return Ok(());
    };
    match errors.column.role {
        Role::ErrorOf(other) if other != of => {
            let why = "These are the errors of another column. Choose those of the values that go in.";
            Err(unfit(Place::Column(ColumnAt { table: 0, column: place }), why))
        }
        _ => Ok(()),
    }
}

/// The rows of a table of bands.
pub(crate) struct Bands {
    /// Each column with the need it is for.
    columns: Vec<(u16, Vec<f64>)>,
}

impl Bands {
    /// The rows of the one table of `request`.
    ///
    /// # Errors
    ///
    /// There are more than a table of bands has.
    pub(crate) async fn read(request: &RequestOwned, desk: &mut Desk) -> Result<Self> {
        let rows = request.tables.first().map_or(0, |table| table.rows);
        if rows > BANDS_MAX {
            let why = format!("It takes a row for each band, {BANDS_MAX} at most, and this table has {rows}. Fit the bands first.");
            return Err(unfit(Place::Table(0), why));
        }
        let read = desk.numbers(BANDS_MAX).await?.into_iter().next().unwrap_or_default();
        let needs = request.tables.iter().take(1).flat_map(|table| table.columns.iter().map(|column| column.need));
        Ok(Self { columns: needs.zip(read).collect() })
    }

    /// The cells for the need at `need`, None where one is missing or infinite. No cells where the table has no such column.
    pub(crate) fn of(&self, need: u16) -> Vec<Option<f64>> {
        let column = self.columns.iter().find(|(of, _)| *of == need);
        let cells = column.map_or(&[][..], |(_, cells)| &cells[..]);
        cells.iter().map(|cell| cell.is_finite().then_some(*cell)).collect()
    }

    /// The values for the need at `value` with their errors from that at `error`. An error below 0 is none.
    pub(crate) fn measures(&self, value: u16, error: u16) -> Vec<Option<Measure>> {
        let errors = self.of(error);
        let error = |row: usize| errors.get(row).copied().flatten().filter(|error| *error >= 0.0);
        let values = self.of(value).into_iter().enumerate();
        values.map(|(row, value)| Some(Measure { value: value?, error: error(row) })).collect()
    }
}

/// A new column of numbers.
pub(crate) fn numbers(name: &str, unit: &str) -> OutputColumnOwned {
    let kind = KindOwned::Number { stored: Stored::F64 };
    new(ColumnOwned { name: name.into(), unit: unit.into(), role: Role::Measured, kind })
}

/// A new column of numbers with that of its errors after it. It stands at `at` among the columns of its table.
pub(crate) fn with_errors(name: &str, unit: &str, at: u16) -> [OutputColumnOwned; 2] {
    let mut errors = numbers(&format!("{name} error"), unit);
    errors.column.role = Role::ErrorOf(at);
    [numbers(name, unit), errors]
}

/// A new column of texts.
pub(crate) fn text(name: &str, role: Role) -> OutputColumnOwned {
    new(ColumnOwned {
        name: name.into(),
        unit: String::new(),
        role,
        kind: KindOwned::Text,
    })
}

const fn new(column: ColumnOwned) -> OutputColumnOwned {
    OutputColumnOwned { column, relation: Relation::New }
}

/// What a step says about itself. All of them stand in one menu and take one table with `needs`.
pub(crate) fn info(id: &str, label: &str, about: &str, settings: &[&str], needs: Vec<NeedOwned>) -> StepInfoOwned {
    StepInfoOwned {
        id: id.into(),
        label: label.into(),
        about: about.into(),
        menu: "Raman".into(),
        settings: settings.iter().map(|&id| id.to_owned()).collect(),
        inputs: vec![InputInfoOwned { label: "Table".into(), tables_min: 1, tables_max: 1, needs }],
        drawn: vec![],
    }
}
