//! Tables of bands whose answer is known, and a step of the module run on them as the app does.

use core::ops::ControlFlow;
use eventfull_dataset::{Column, ColumnIndex, Columns, Condition, Conditions, HeldTable, Role, TableSource as _, Values};
use eventfull_step_module::module_api::GroupValueOwned;
use eventfull_step_module::tables::JobErrorOwned;
use eventfull_step_module::{Module, value};
use eventfull_table_testkit::given_settings;
use sw_raman::LaserSettings;
use sw_step_run::{GoesIn, Made, RunError, StepError, proposed, run};

/// The table of a fit with these bands: place, height and area, each with its error.
pub struct Bands<'a> {
    /// Place and its error.
    pub places: &'a [(f64, f64)],
    /// Height and its error.
    pub heights: &'a [(f64, f64)],
    /// Area and its error.
    pub areas: &'a [(f64, f64)],
}

/// Bands of which only the places matter.
pub fn at(places: &[f64]) -> HeldTable {
    let places: Vec<(f64, f64)> = places.iter().map(|place| (*place, 0.5)).collect();
    let ones = vec![(1.0, 0.1); places.len()];
    Bands { places: &places, heights: &ones, areas: &ones }.table(None)
}

impl Bands<'_> {
    /// The table, with the laser among its conditions.
    pub fn table(&self, laser: Option<f64>) -> HeldTable {
        let mut columns = Vec::new();
        let mut cells = Vec::new();
        for (name, unit, role, of) in [
            ("Place", "1/cm", Role::Independent, self.places),
            ("Height", "V", Role::Measured, self.heights),
            ("Area", "V/cm", Role::Measured, self.areas),
        ] {
            columns.push(Column::number(name, unit).role(role));
            columns.push(Column::number(&format!("{name} error"), unit).role(Role::ErrorOf(name.into())));
            cells.push(Values::Numbers(of.iter().map(|(value, _)| *value).collect()));
            cells.push(Values::Numbers(of.iter().map(|(_, error)| *error).collect()));
        }
        held(columns, cells, laser)
    }
}

/// An axis alone.
pub fn axis(name: &str, unit: &str, places: &[f64], laser: Option<f64>) -> HeldTable {
    let column = Column::number(name, unit).role(Role::Independent);
    held(vec![column], vec![Values::Numbers(places.to_vec())], laser)
}

/// A table of these columns, made with this laser.
pub fn held(columns: Vec<Column>, cells: Vec<Values>, laser: Option<f64>) -> HeldTable {
    let conditions = laser.map(|laser| Condition::number("Laser", laser, "nm")).into_iter().collect();
    let conditions = Conditions::new(conditions).expect("a condition");
    HeldTable::new(Columns::new(columns).expect("columns"), conditions, cells).expect("a table")
}

/// The laser as a setting.
pub fn laser(wavelength: f64) -> GroupValueOwned {
    value(&LaserSettings { wavelength: Some(wavelength) }).expect("it has bytes")
}

/// Runs the step `id` of this module, with the columns the app proposes and `given` in the place of the defaults.
pub fn ran(id: &str, table: &HeldTable, given: &[GroupValueOwned]) -> Result<Made, StepError> {
    ran_of(&sw_raman::module(), id, table, given)
}

/// The same for the step of any module.
pub fn ran_of(module: &Module, id: &str, table: &HeldTable, given: &[GroupValueOwned]) -> Result<Made, StepError> {
    let shape = module.shape().expect("the module describes itself");
    let info = module.steps().steps.into_iter().find(|info| info.id == id).expect("the step");
    let needs = proposed(&info.inputs[0].needs, table.columns());
    let columns = (0..).zip(needs).flat_map(|(need, columns)| columns.into_iter().map(move |column| (column, need)));
    let goes_in = GoesIn {
        input: 0,
        name: "Sample".into(),
        table,
        columns: columns.collect(),
    };
    let settings = given_settings(&shape, &info.settings, given);
    run(module, &info, &[goes_in], settings, &|_| ControlFlow::Continue(()))
}

/// The numbers of a column that came out in the first table.
#[track_caller]
pub fn numbers(made: &Made, name: &str) -> Vec<f64> {
    let table = &made.tables[0].table;
    let cells = table.cells(place(table, name)).expect("the column");
    cells.numbers().expect("numbers").to_vec()
}

/// The texts of a column that came out in the first table, empty where one is missing.
#[track_caller]
pub fn texts(made: &Made, name: &str) -> Vec<String> {
    let table = &made.tables[0].table;
    match table.cells(place(table, name)).expect("the column") {
        Values::Texts(texts) => texts.iter().map(|text| text.as_deref().unwrap_or_default().to_owned()).collect(),
        other => panic!("no texts: {other:?}"),
    }
}

fn place(table: &HeldTable, name: &str) -> ColumnIndex {
    let is_it = |at: &ColumnIndex| table.columns().get(*at).is_ok_and(|column| column.name == name);
    table.columns().places().into_iter().find(is_it).unwrap_or_else(|| panic!("no column {name}"))
}

/// The notes of a result, a line each.
pub fn notes(made: &Made) -> String {
    made.findings.notes.iter().map(|note| format!("{}\n", note.text)).collect()
}

/// The names of the figures of a result.
pub fn figures(made: &Made) -> Vec<&str> {
    made.findings.figures.iter().map(|figure| figure.name.as_str()).collect()
}

/// Fails unless the two are at most `off` apart.
#[track_caller]
pub fn near(is: f64, expected: f64, off: f64) {
    assert!((is - expected).abs() <= off, "{is} is not within {off} of {expected}");
}

/// Why a step made nothing.
#[track_caller]
pub fn refusal(made: Result<Made, StepError>) -> String {
    match made {
        Err(StepError::Run(RunError::Module(JobErrorOwned::Unfit { reason, .. } | JobErrorOwned::Setting { reason, .. }))) => reason,
        other => panic!("it was not refused: {other:?}"),
    }
}
