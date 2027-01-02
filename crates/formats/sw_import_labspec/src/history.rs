//! The table `Hist`: what was done to a spectrum.

use exact_units::origins::UnixNanos;

use crate::Table;

/// A moment of the calendar in UTC.
pub type Date = UnixNanos<i64>;

/// A setting of a [Step]: `Degree=4`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    /// Its name; empty where the text has no `=`.
    pub name: String,
    /// What it is set to.
    pub value: String,
}

/// One step of a spectrum's history: the measurement, or a change made to it after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// When, in UTC; None where the file has no time for it.
    pub at: Option<Date>,
    /// What was done: `Acquired`, `Baseline:Auto`.
    pub operation: String,
    /// With which settings.
    pub parameters: Vec<Parameter>,
    /// The settings as the file writes them: `Type=Polynom, Degree=4`.
    pub parameters_text: String,
}

/// The steps in the order of the file.
pub(crate) fn steps(tables: &[Table]) -> Vec<Step> {
    let Some(table) = tables.iter().find(|t| t.kind == "Hist") else {
        return Vec::new();
    };
    let dates = table.dates("Date").unwrap_or_default();
    let operations = table.texts("Operation").unwrap_or_default();
    let parameters = table.texts("Param").unwrap_or_default();
    let step = |row: usize| {
        let parameters_text = parameters.get(row).cloned().unwrap_or_default();
        Step {
            at: dates.get(row).copied(),
            operation: operations.get(row).cloned().unwrap_or_default(),
            parameters: split(&parameters_text),
            parameters_text,
        }
    };
    (0..table.rows.len()).map(step).collect()
}

fn split(text: &str) -> Vec<Parameter> {
    let parts = text.split(',').map(str::trim).filter(|part| !part.is_empty());
    parts
        .map(|part| {
            let (name, value) = part.split_once('=').unwrap_or(("", part));
            Parameter { name: name.trim().to_owned(), value: value.trim().to_owned() }
        })
        .collect()
}
