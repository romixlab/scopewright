//! The curve of a step: two columns of a table, the axis across and the values over it.

use core::fmt::Display;
use eventfull_curve::{Curve, Run, Turn};
use eventfull_step_module::api::{RequestOwned, RoleNeeded};
use eventfull_step_module::tables::{ColumnAt, ColumnOwned, JobErrorOwned, Place};
use eventfull_step_module::{Desk, Result, column, share, unfit};

/// The column across, the first need of each step.
pub(crate) const ACROSS: ColumnAt = ColumnAt { table: 0, column: 0 };
/// The values, the second.
pub(crate) const VALUES: ColumnAt = ColumnAt { table: 0, column: 1 };
/// The most rows of a curve a step takes.
const ROWS_MAX: u64 = eventfull_curve::POINTS_MAX as u64;

/// What each step needs of its curve.
pub(crate) fn needs() -> Vec<eventfull_step_module::api::NeedOwned> {
    vec![
        eventfull_step_module::need("Axis across", RoleNeeded::Independent),
        eventfull_step_module::need("Values", RoleNeeded::Measured),
    ]
}

/// The two columns as the request describes them.
pub(crate) fn columns(request: &RequestOwned) -> Result<(ColumnOwned, ColumnOwned)> {
    Ok((column(request, ACROSS)?.clone(), column(request, VALUES)?.clone()))
}

/// The curve of a table, its places rising.
pub(crate) struct Line {
    pub(crate) x: Vec<f64>,
    pub(crate) y: Vec<f64>,
    /// Whether the table has them falling.
    is_turned: bool,
}

impl Line {
    /// The rows of the request's one table.
    pub(crate) async fn read(desk: &mut Desk) -> Result<Self> {
        let columns = desk.numbers(ROWS_MAX).await?.into_iter().next().unwrap_or_default();
        let mut columns = columns.into_iter();
        let (mut x, mut y) = (columns.next().unwrap_or_default(), columns.next().unwrap_or_default());
        let is_turned = matches!((x.first(), x.last()), (Some(first), Some(last)) if first > last);
        if is_turned {
            x.reverse();
            y.reverse();
        }
        Ok(Self { x, y, is_turned })
    }

    /// The curve; an error where its places do not rise or fall all the way.
    pub(crate) fn curve(&self) -> Result<Curve<'_>> {
        Curve::new(&self.x, &self.y).map_err(|error| refused(ACROSS, error))
    }

    /// Values over the same places, in the order of the table's rows.
    pub(crate) fn as_rows(&self, mut values: Vec<f64>) -> Vec<f64> {
        if self.is_turned {
            values.reverse();
        }
        values
    }
}

/// Why the curve or a setting cannot be used, told at a column.
pub(crate) fn refused(at: ColumnAt, error: impl Display) -> JobErrorOwned {
    unfit(Place::Column(at), format!("{error}."))
}

/// Runs `run` to its end, and says after each turn how far it is.
///
/// The share is held against the most rounds there can be: one that is done early ends far below all of it.
pub(crate) async fn through<T>(desk: &mut Desk, mut run: Run<T>) -> Result<T> {
    loop {
        match run.turn().map_err(|error| refused(VALUES, error))? {
            Turn::More(rest) => {
                desk.rest(Some(share(rest.done()))).await;
                run = rest;
            }
            Turn::Done(made) => return Ok(made),
        }
    }
}
