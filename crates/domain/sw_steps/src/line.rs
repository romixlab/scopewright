//! The curve of a step: two columns of a table, the axis across and the values over it.

use crate::words::{named, sentence};
use core::fmt::Display;
use eventfull_curve::{Curve, CurveError, Run, Turn};
use eventfull_step_module::api::{
    DrawnOwned, InputInfoOwned, NeedOwned, OutputColumnOwned, OutputOwned, Relation, RequestOwned, RoleNeeded, Rows, StepInfoOwned,
};
use eventfull_step_module::tables::{ColumnAt, ColumnOwned, JobErrorOwned, KindOwned, Place, Role, Stored};
use eventfull_step_module::{Desk, Group, Refused, Result, column, need, share, unfit};

/// The column across, the first need of each step.
pub(crate) const ACROSS: ColumnAt = ColumnAt { table: 0, column: 0 };
/// The values, the second.
pub(crate) const VALUES: ColumnAt = ColumnAt { table: 0, column: 1 };
/// The most rows of a curve a step takes.
pub(crate) const ROWS_MAX: u64 = eventfull_curve::POINTS_MAX as u64;

/// A field of a settings group that cannot be used, and why, as a sentence.
pub(crate) type Field = (&'static str, String);

/// The one curve each step takes.
pub(crate) fn curve_in() -> InputInfoOwned {
    InputInfoOwned {
        label: "Curve".into(),
        tables_min: 1,
        tables_max: 1,
        needs: needs(),
    }
}

/// A step on one curve with the settings `G`, of which a person draws those in `drawn`.
pub(crate) fn on_curve<G: Group>(id: &str, label: &str, menu: &str, about: &str, drawn: Vec<DrawnOwned>) -> StepInfoOwned {
    StepInfoOwned {
        id: id.into(),
        label: label.into(),
        about: about.into(),
        menu: menu.into(),
        settings: vec![G::ID.into()],
        inputs: vec![curve_in()],
        drawn,
    }
}

fn needs() -> Vec<NeedOwned> {
    vec![need("Axis across", RoleNeeded::Independent), need("Values", RoleNeeded::Measured)]
}

/// The two columns as the request describes them, and as the columns made from them are described.
pub(crate) fn columns(request: &RequestOwned) -> Result<(ColumnOwned, ColumnOwned)> {
    let (across, values) = (column(request, ACROSS)?, column(request, VALUES)?);
    if across.name == values.name {
        return Err(unfit(Place::Column(VALUES), "The values are the column across: choose another one."));
    }
    let out = |column: &ColumnOwned, role| ColumnOwned {
        role,
        kind: KindOwned::Number { stored: Stored::F64 },
        ..column.clone()
    };
    Ok((out(across, Role::Independent), out(values, Role::Measured)))
}

/// A column that comes out.
pub(crate) const fn made(column: ColumnOwned, relation: Relation) -> OutputColumnOwned {
    OutputColumnOwned { column, relation }
}

/// A table with the rows of the curve: the values without `what`, and beside them what was taken away.
pub(crate) fn taken_away(table: &str, values: ColumnOwned, what: &str) -> OutputOwned {
    let removed = ColumnOwned { name: named(&values.name, what), ..values.clone() };
    OutputOwned {
        name: table.into(),
        rows: Rows::Of { table: 0 },
        columns: vec![made(values, Relation::Replaces(VALUES)), made(removed, Relation::TakenFrom(VALUES))],
        conditions: vec![],
    }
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
        Ok(Self::of(desk.numbers(ROWS_MAX).await?.into_iter().next().unwrap_or_default()))
    }

    /// The first two of `columns`, or the first alone.
    pub(crate) fn of(columns: Vec<Vec<f64>>) -> Self {
        let mut columns = columns.into_iter();
        let (mut x, mut y) = (columns.next().unwrap_or_default(), columns.next().unwrap_or_default());
        let is_turned = matches!((x.first(), x.last()), (Some(first), Some(last)) if first > last);
        if is_turned {
            x.reverse();
            y.reverse();
        }
        Self { x, y, is_turned }
    }

    /// The curve; an error where its places do not rise or fall all the way, or a number is infinite.
    pub(crate) fn curve(&self) -> Result<Curve<'_>> {
        Curve::new(&self.x, &self.y).map_err(|error| self.no_curve(ACROSS, error))
    }

    /// Why the rows are no curve over the places at `across`, with the row as the table counts it, 1 the first.
    pub(crate) fn no_curve(&self, across: ColumnAt, error: CurveError) -> JobErrorOwned {
        let in_table = |row: usize| if self.is_turned { self.x.len() - row } else { row + 1 };
        match error {
            CurveError::NotFinite { row } if self.x.get(row).is_some_and(|x| x.is_finite()) => unfit(
                Place::Column(VALUES),
                format!("Row {} holds an infinite number. Take it out, or make it a missing cell.", in_table(row)),
            ),
            CurveError::NotFinite { row } => unfit(
                Place::Column(across),
                format!("Row {} has no place on the axis: the number is missing or infinite.", in_table(row)),
            ),
            CurveError::NotRising { row } => unfit(
                Place::Column(across),
                format!(
                    "The places must all rise or all fall, each another one, and at row {} they do not.",
                    // the pair of a turned curve has its later row before the other
                    in_table(row) + usize::from(self.is_turned)
                ),
            ),
            other => refused(across, other),
        }
    }

    /// The lowest and the highest place; None without rows.
    pub(crate) fn ends(&self) -> Option<(f64, f64)> {
        self.x.first().copied().zip(self.x.last().copied())
    }

    /// Values over the same places, in the order of the table's rows.
    pub(crate) fn as_rows(&self, mut values: Vec<f64>) -> Vec<f64> {
        if self.is_turned {
            values.reverse();
        }
        values
    }
}

/// Refuses the places of column `at`, in the unit `places`, where the axis is in another; `why` says so of both units.
pub(crate) fn same_unit((places, axis): (&str, &str), at: ColumnAt, why: impl FnOnce(&str, &str) -> String) -> Result<()> {
    if places == axis {
        return Ok(());
    }
    Err(unfit(Place::Column(at), why(places, axis)))
}

/// Why the curve cannot be used, told at a column.
pub(crate) fn refused(at: ColumnAt, error: impl Display) -> JobErrorOwned {
    unfit(Place::Column(at), sentence(error))
}

/// A field of `G` that cannot be used.
pub(crate) fn refuse<G: Group>((field, why): Field) -> JobErrorOwned {
    Refused::of::<G>(field, why).into()
}

/// What makes an error of the curve crate one of the field `name`.
pub(crate) fn at(name: &'static str) -> impl Fn(CurveError) -> Field {
    move |error| (name, sentence(error))
}

/// Runs `run` to its end, and says after each turn how far it is.
///
/// The share is held against the most rounds there can be: one that is done early ends far below all of it.
pub(crate) async fn through<T>(desk: &mut Desk, run: Run<T>) -> Result<T> {
    turns(desk, run, [0.0, 1.0]).await.map_err(|error| refused(VALUES, error))
}

/// [through] for one of several runs, which takes the work from the first to the second of `part`, shares of 0 to 1.
pub(crate) async fn turns<T>(desk: &mut Desk, mut run: Run<T>, part: [f64; 2]) -> core::result::Result<T, CurveError> {
    let [from, to] = part;
    loop {
        match run.turn()? {
            Turn::More(rest) => {
                desk.rest(Some(share(from + (to - from) * rest.done()))).await;
                run = rest;
            }
            Turn::Done(made) => return Ok(made),
        }
    }
}
