//! The plot that a table opens with.

use eventfull_dataset::{Column, Columns, Role};
use eventfull_dataset_view::{Across, CurveSpec, Drawn, PlotSpec, Side, ViewError};

/// The plot of a table of `columns` that nobody arranged yet.
///
/// It is [PlotSpec::first], but for a table with [a sample in each row](has_samples): that is drawn over the names of the
/// rows, a point each.
///
/// # Errors
///
/// The table has no column of numbers to draw.
pub fn first_plot(columns: &Columns) -> Result<PlotSpec, ViewError> {
    if !has_samples(columns) {
        return PlotSpec::first(columns);
    }
    let mut measured = columns.iter().filter(|column| column.is_number() && column.role == Role::Measured);
    let left = measured.next().ok_or(ViewError::Nothing)?;
    let right = measured.find(|column| column.unit.factor_to(&left.unit).is_none());
    let curve = |column: &Column, side| CurveSpec { column: column.name.clone(), side, drawn: Drawn::Points };
    let curves = core::iter::once(curve(left, Side::Left)).chain(right.map(|right| curve(right, Side::Right)));
    Ok(PlotSpec {
        across: Across::Rows,
        curves: curves.collect(),
        ..PlotSpec::default()
    })
}

/// Whether each row is a sample of its own: its name comes first, then what it was measured under, or numbers with errors.
/// Such rows are in no order, so a line along a condition would jump back and forth.
fn has_samples(columns: &Columns) -> bool {
    let is_named = columns.iter().next().is_some_and(|column| column.role == Role::Label);
    is_named && columns.iter().any(|column| matches!(column.role, Role::Independent | Role::ErrorOf(_)))
}
