//! The bands of a fit as a table with a row for each, for a step that works on bands.

use super::FitSettingsOwned;
use super::found::reference;
use crate::line::{ACROSS, made};
use crate::units::product;
use eventfull_curve::{Estimate, Fit, FittedBand, Role as Part};
use eventfull_step_module::api::{OutputColumnOwned, OutputOwned, Relation, Rows};
use eventfull_step_module::tables::{CellsOwned, ColumnOwned, Role};

/// The table as it is planned, its columns in the order of [cells]. The place stands for the axis across, so that in a recipe
/// the bands take the place of the curve.
pub(super) fn table(across: &ColumnOwned, values: &ColumnOwned) -> OutputOwned {
    let column = |name: &str, unit: &str, role| ColumnOwned {
        name: name.to_owned(),
        unit: unit.to_owned(),
        role,
        kind: values.kind.clone(),
    };
    let area = product(&values.unit, &across.unit);
    let measures = [
        ("Place", across.unit.as_str(), Role::Independent),
        ("Width", across.unit.as_str(), Role::Measured),
        ("Height", values.unit.as_str(), Role::Measured),
        ("Area", area.as_str(), Role::Measured),
    ];
    let mut columns: Vec<OutputColumnOwned> = Vec::new();
    for ((name, unit, role), at) in measures.into_iter().zip((0_u16..).step_by(2)) {
        let relation = if at == 0 { Relation::Replaces(ACROSS) } else { Relation::New };
        columns.push(made(column(name, unit, role), relation));
        columns.push(made(column(&format!("{name} error"), unit, Role::ErrorOf(at)), Relation::New));
    }
    for name in ["Height correlation", "Area correlation"] {
        columns.push(made(column(name, "", Role::Measured), Relation::New));
    }
    OutputOwned {
        name: "Bands".into(),
        rows: Rows::Own { rows: None },
        columns,
        conditions: vec![],
    }
}

/// The cells of [table], a row for each band in the order of the fit. What a fit does not know is a missing cell.
pub(super) fn cells(fit: &Fit, own: &FitSettingsOwned) -> Vec<CellsOwned> {
    let parts: [fn(&FittedBand) -> Option<Estimate>; 4] = [
        |band| band.get(Part::Centre),
        |band| Some(band.full_width),
        |band| band.get(Part::Height),
        |band| Some(band.area),
    ];
    let finite = |number: Option<f64>| number.filter(|number| number.is_finite()).unwrap_or(f64::NAN);
    let mut columns: Vec<Vec<f64>> = Vec::new();
    for part in parts {
        let found: Vec<Option<Estimate>> = fit.bands.iter().map(part).collect();
        columns.push(found.iter().map(|found| finite(found.map(|found| found.value))).collect());
        columns.push(found.iter().map(|found| finite(found.and_then(|found| found.error))).collect());
    }
    let over = reference(fit, own);
    let bands = || 0..fit.bands.len();
    columns.push(bands().map(|band| finite(over.and_then(|over| fit.height_correlation(band, over)))).collect());
    columns.push(bands().map(|band| finite(over.and_then(|over| fit.area_correlation(band, over)))).collect());
    columns.into_iter().map(CellsOwned::numbers).collect()
}
