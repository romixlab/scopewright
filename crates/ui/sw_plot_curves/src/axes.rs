//! What the axes of a plot take of another table.

use crate::curves::Added;
use eventfull_dataset::{Column, Columns, Role, Unit};
use eventfull_dataset_view::{Across, PlotSpec, Side};

/// The axes of a plot: what lies across, and the unit of each side where a curve stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Axes {
    /// The name and the unit; `None` for the rows in their order.
    across: Option<(String, Unit)>,
    left: Option<Unit>,
    right: Option<Unit>,
}

/// A unit in a sentence.
fn named(unit: &Unit) -> String {
    if unit.is_none() {
        "no unit".to_owned()
    } else {
        unit.symbol().to_owned()
    }
}

/// Whether numbers in the two units can share an axis.
fn goes_with(a: &Unit, b: &Unit) -> bool {
    a.factor_to(b).is_some()
}

/// Whether a plot draws `column` by itself: numbers that are not the error of another column.
fn is_drawable(column: &Column) -> bool {
    column.is_number() && !matches!(column.role, Role::ErrorOf(_))
}

impl Axes {
    /// The axes of `spec` over a table of `columns`.
    pub fn of(columns: &Columns, spec: &PlotSpec) -> Self {
        let unit = |name: &str| Some(columns.get(columns.find_number(name).ok()?).ok()?.unit.clone());
        let first = |side: Side| unit(&spec.curves.iter().find(|curve| curve.side == side)?.column);
        let across = match &spec.across {
            Across::Rows => None,
            Across::Column(name) => Some((name.clone(), unit(name).unwrap_or_default())),
        };
        Self { across, left: first(Side::Left), right: first(Side::Right) }
    }

    /// The unit of the axis at `side`; `None` where no curve stands there.
    pub fn unit(&self, side: Side) -> Option<&Unit> {
        match side {
            Side::Left => self.left.as_ref(),
            Side::Right => self.right.as_ref(),
        }
    }

    /// Lets a curve in `unit` stand at `side`: the first gives the axis its unit.
    pub(crate) fn stand(&mut self, side: Side, unit: &Unit) {
        let here = match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        };
        here.get_or_insert_with(|| unit.clone());
    }

    /// Why the axis at `side` takes no column of a table of `table`, as a sentence; `None` where it takes one.
    pub fn refuses_table(&self, side: Side, table: &[Column]) -> Option<String> {
        let mut drawable = table.iter().filter(|column| is_drawable(column)).peekable();
        if drawable.peek().is_none() {
            return Some("It has no column of numbers.".to_owned());
        }
        if !drawable.any(|column| self.refuses_column(side, column).is_none()) {
            let unit = self.unit(side).map(named).unwrap_or_default();
            return Some(format!("None of its columns goes with {unit}, the unit of this axis."));
        }
        self.lies_across(table, "").err()
    }

    /// Why the axis at `side` does not take `column`, as a sentence; `None` where it does.
    pub fn refuses_column(&self, side: Side, column: &Column) -> Option<String> {
        let unit = self.unit(side).filter(|unit| !goes_with(&column.unit, unit))?;
        Some(format!("It is in {}, the axis in {}.", named(&column.unit), named(unit)))
    }

    /// The columns of `table` that can lie across this plot; none where the rows do.
    pub fn takes_across<'c>(&'c self, table: &'c [Column]) -> impl Iterator<Item = &'c Column> {
        let unit = self.across.as_ref().map(|(_, unit)| unit);
        table
            .iter()
            .filter(move |column| is_drawable(column) && unit.is_some_and(|unit| goes_with(&column.unit, unit)))
    }

    /// The column of `table` that lies across for its column `curve`: of those in the unit of the axis one that was set,
    /// best of the same name. `None` where the rows lie across.
    fn lies_across(&self, table: &[Column], curve: &str) -> Result<Option<String>, String> {
        let Some((name, unit)) = &self.across else {
            return Ok(None);
        };
        let rank = |column: &Column| {
            let is_set = column.role == Role::Independent;
            (column.name != curve, is_set, column.name == *name)
        };
        // of two alike the first
        let best = self.takes_across(table).fold(None::<&Column>, |best, column| match best {
            Some(best) if rank(best) >= rank(column) => Some(best),
            _ => Some(column),
        });
        let best = best.ok_or_else(|| format!("It has no column that goes with {}, the unit across.", named(unit)))?;
        Ok(Some(best.name.clone()))
    }

    /// The column of `table` that lies across for `added`, and the unit of its curve, or why it can't be drawn.
    pub(crate) fn fit(&self, added: &Added, table: &Columns) -> Result<(Option<String>, Unit), String> {
        let number = |name: &str| table.find_number(name).and_then(|at| table.get(at)).map_err(|why| why.to_string());
        let column = number(&added.column)?;
        if let Some(why) = self.refuses_column(added.side, column) {
            return Err(why);
        }
        let columns: Vec<Column> = table.iter().cloned().collect();
        let across = match (&self.across, &added.across) {
            (Some((_, unit)), Some(chosen)) => {
                let across = number(chosen)?;
                if !goes_with(&across.unit, unit) {
                    return Err(format!("{chosen} is in {}, the axis across in {}.", named(&across.unit), named(unit)));
                }
                Some(chosen.clone())
            }
            _ => self.lies_across(&columns, &added.column)?,
        };
        Ok((across, column.unit.clone()))
    }

    /// The name of what lies across; `None` for the rows.
    pub(crate) fn across(&self) -> Option<&str> {
        self.across.as_ref().map(|(name, _)| name.as_str())
    }
}
