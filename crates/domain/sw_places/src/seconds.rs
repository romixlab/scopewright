//! A table whose times are numbers: the clock of a recording is known in its own project alone.

use core::ops::Range;
use eventfull_core::ClockKey;
use eventfull_dataset::{
    Column, ColumnIndex, ColumnKind, Columns, Conditions, DatasetError, Page, RowCount, RowIndex, TableSource, TableState, Values,
};

/// Nanoseconds in a second.
const SECOND: f64 = 1e9;

/// `table` with its columns of times told in seconds.
pub(crate) struct Seconds<'a> {
    table: &'a dyn TableSource,
    columns: Columns,
    /// What is added to the ticks of each column, in the order of the columns; `None` for one of another kind.
    shifts: Vec<Option<i64>>,
}

impl<'a> Seconds<'a> {
    /// `table`, a time as the seconds since the zero that `shift` leads its clock to: the start of the session. A clock
    /// without a shift is told in its own seconds.
    pub(crate) fn new(table: &'a dyn TableSource, shift: &dyn Fn(ClockKey) -> Option<i64>) -> Result<Self, DatasetError> {
        let mut columns = Vec::new();
        let mut shifts = Vec::new();
        for column in table.columns().iter() {
            match column.kind {
                ColumnKind::Time(clock) => {
                    columns.push(Column { role: column.role.clone(), ..Column::number(&column.name, "s") });
                    shifts.push(Some(shift(clock).unwrap_or(0)));
                }
                _ => {
                    columns.push(column.clone());
                    shifts.push(None);
                }
            }
        }
        Ok(Self { table, columns: Columns::new(columns)?, shifts })
    }
}

impl TableSource for Seconds<'_> {
    fn columns(&self) -> &Columns {
        &self.columns
    }

    fn conditions(&self) -> &Conditions {
        self.table.conditions()
    }

    fn row_count(&self) -> RowCount {
        self.table.row_count()
    }

    fn state(&self) -> TableState {
        self.table.state()
    }

    fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
        let page = self.table.rows(columns, rows)?;
        let told = page.columns().iter().map(|(at, values)| {
            let shift = usize::try_from(at.get()).ok().and_then(|at| self.shifts.get(at).copied().flatten());
            let values = match (values, shift) {
                (Values::Times(ticks), Some(shift)) => {
                    let second = |tick: i64| tick.saturating_add(shift) as f64 / SECOND;
                    Values::Numbers(ticks.iter().map(|tick| tick.map_or(f64::NAN, |tick| second(tick.0))).collect())
                }
                _ => values.clone(),
            };
            (*at, values)
        });
        Page::new(page.rows().to_vec(), told.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::Seconds;
    use eventfull_core::ClockKey;
    use eventfull_dataset::{Column, ColumnIndex, ColumnKind, Columns, Conditions, HeldTable, TableSource as _, Values};
    use eventfull_time::Tick;

    #[test]
    fn a_time_is_told_in_seconds_of_the_session() {
        let columns = vec![Column::new("at", ColumnKind::Time(ClockKey(7))), Column::number("gain", "dB")];
        let cells = vec![Values::Times(vec![Some(Tick(500_000_000)), None]), Values::Numbers(vec![1.0, 2.0])];
        let columns = Columns::new(columns).expect("two columns");
        let table = HeldTable::new(columns, Conditions::default(), cells).expect("a table");
        let shift = |clock: ClockKey| (clock == ClockKey(7)).then_some(1_000_000_000);
        let told = Seconds::new(&table, &shift).expect("the same columns");
        let at = told.columns().get(ColumnIndex::new(0)).expect("the first");
        assert_eq!((at.name.as_str(), at.unit.symbol()), ("at", "s"));

        let page = told.rows(&[ColumnIndex::new(1), ColumnIndex::new(0)], told.all_rows()).expect("rows");
        assert_eq!(page.column(ColumnIndex::new(1)), Some(&Values::Numbers(vec![1.0, 2.0])));
        let Some(Values::Numbers(at)) = page.column(ColumnIndex::new(0)) else {
            panic!("numbers")
        };
        assert_eq!(at.first(), Some(&1.5));
        assert!(at.last().is_some_and(|missing| missing.is_nan()));
    }
}
