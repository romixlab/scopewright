//! A table as a plot of several reads it: its own columns lifted, and empty ones for the curves of the others.

use crate::curves::Lift;
use eventfull_dataset::{
    ColumnFacts, ColumnIndex, Columns, Conditions, DatasetError, Page, RowCount, RowIndex, RowSet, TableSource, TableState, Values, scan,
};
use std::num::{NonZeroU32, NonZeroU64};
use std::ops::{ControlFlow, Range};
use std::sync::Arc;

/// Where the cells of a column come from.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Cells {
    /// Nowhere: every cell is missing.
    Missing,
    /// A column of the table.
    Of(ColumnIndex, Lift),
}

impl Cells {
    /// The cells in the rows of `page`, a page of the table.
    fn of(self, page: &Page) -> Result<Values, DatasetError> {
        let Cells::Of(at, lift) = self else {
            return Ok(Values::Numbers(vec![f64::NAN; page.len()]));
        };
        let values = page.column(at).ok_or(DatasetError::NoColumnAt(at))?;
        Ok(match values.numbers().filter(|_| !lift.is_none()) {
            Some(numbers) => Values::Numbers(numbers.iter().map(|value| lift.of(*value)).collect()),
            None => values.clone(),
        })
    }
}

/// A view of `inner`. Its rows are those of the table, under the same numbers.
pub(crate) struct View {
    inner: Arc<dyn TableSource>,
    columns: Columns,
    /// As many as there are columns.
    cells: Vec<Cells>,
}

impl View {
    /// `columns` over `inner`, each with where its cells come from.
    pub(crate) fn new(inner: Arc<dyn TableSource>, columns: Columns, cells: Vec<Cells>) -> Self {
        debug_assert_eq!(columns.len(), cells.len(), "each column of a view says where its cells come from");
        Self { inner, columns, cells }
    }

    fn cells(&self, column: ColumnIndex) -> Result<Cells, DatasetError> {
        let cells = self.cells.get(column.get() as usize);
        cells.copied().ok_or(DatasetError::NoColumnAt(column))
    }

    /// What `read` gives of the columns of the table under `columns`, as these.
    fn page(&self, columns: &[ColumnIndex], read: impl FnOnce(&[ColumnIndex]) -> Result<Page, DatasetError>) -> Result<Page, DatasetError> {
        let mut asked = Vec::new();
        for column in columns {
            if let Cells::Of(at, _) = self.cells(*column)?
                && !asked.contains(&at)
            {
                asked.push(at);
            }
        }
        let page = read(&asked)?;
        let given = columns.iter().map(|column| Ok((*column, self.cells(*column)?.of(&page)?)));
        let given = given.collect::<Result<_, DatasetError>>()?;
        Page::new(page.rows().to_vec(), given)
    }

    /// What `column` holds once `facts` of the table are lifted by `lift`.
    fn lifted(&self, column: ColumnIndex, facts: ColumnFacts, lift: Lift) -> Result<ColumnFacts, DatasetError> {
        let of = |value: Option<f64>| value.map(|value| lift.of(value)).filter(|value| value.is_finite());
        let moved = ColumnFacts {
            least: of(facts.least),
            most: of(facts.most),
            last: of(facts.last),
            ..facts
        };
        if lift.shift() == 0.0 {
            return Ok(ColumnFacts { least_positive: of(facts.least_positive), ..moved });
        }
        // a shift moves values over 0
        if moved.least.is_none_or(|least| least > 0.0) {
            return Ok(ColumnFacts {
                not_positive: RowCount::new(0),
                least_positive: moved.least,
                ..moved
            });
        }
        if moved.most.is_some_and(|most| most <= 0.0) {
            let finite = facts.rows.get().saturating_sub(facts.missing.get()).saturating_sub(facts.infinite.get());
            return Ok(ColumnFacts {
                not_positive: RowCount::new(finite),
                least_positive: None,
                ..moved
            });
        }
        let mut read = ColumnFacts::default();
        scan(self, &[column], self.all_rows(), |page| {
            page.columns().iter().for_each(|(_, values)| read.add(values));
            ControlFlow::Continue(())
        })?;
        Ok(read)
    }
}

impl TableSource for View {
    fn columns(&self) -> &Columns {
        &self.columns
    }

    fn conditions(&self) -> &Conditions {
        self.inner.conditions()
    }

    fn row_count(&self) -> RowCount {
        self.inner.row_count()
    }

    fn state(&self) -> TableState {
        self.inner.state()
    }

    fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
        self.page(columns, |asked| self.inner.rows(asked, rows))
    }

    fn every_nth(&self, columns: &[ColumnIndex], rows: Range<RowIndex>, step: NonZeroU64) -> Result<Page, DatasetError> {
        self.page(columns, |asked| self.inner.every_nth(asked, rows, step))
    }

    fn picked(&self, columns: &[ColumnIndex], rows: &RowSet) -> Result<Page, DatasetError> {
        self.page(columns, |asked| self.inner.picked(asked, rows))
    }

    fn reduced(&self, columns: &[ColumnIndex], rows: Range<RowIndex>, buckets: NonZeroU32) -> Result<Page, DatasetError> {
        // a lift keeps the order of the values, so the peaks are in the same rows
        self.page(columns, |asked| self.inner.reduced(asked, rows, buckets))
    }

    fn facts(&self, column: ColumnIndex) -> Result<ColumnFacts, DatasetError> {
        match self.cells(column)? {
            Cells::Missing => {
                let rows = self.row_count();
                Ok(ColumnFacts { rows, missing: rows, ..ColumnFacts::default() })
            }
            Cells::Of(at, lift) => {
                let facts = self.inner.facts(at)?;
                if lift.is_none() {
                    Ok(facts)
                } else {
                    self.lifted(column, facts, lift)
                }
            }
        }
    }
}
