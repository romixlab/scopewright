//! The moment of a row on the timeline (DATA-7): rows picked in a table with a time column move the timeline there.

use crate::open::OpenTable;
use crate::picked::Picked;
use crate::reading::{Reader, Reading};
use egui::Context;
use eventfull_core::{ClockKey, Tick};
use eventfull_dataset::{Cell, ColumnIndex, ColumnKind, RowIndex, TableSource};

/// When the rows picked in a table are, on the clock of its time column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowTimes {
    /// The clock of the column.
    pub clock: ClockKey,
    /// The time of the first row picked.
    pub first: Tick,
    /// The time of the last one; that of the first where one row is picked.
    pub last: Tick,
}

/// The first time column of `source`, with its clock.
fn time_column(source: &dyn TableSource) -> Option<(ColumnIndex, ClockKey)> {
    let columns = source.columns();
    let of = |at: ColumnIndex| match columns.get(at).ok()?.kind {
        ColumnKind::Time(clock) => Some((at, clock)),
        _ => None,
    };
    columns.places().into_iter().find_map(of)
}

/// The time of `row`; `None` for a cell without one, and a row that is not there.
fn time_at(source: &dyn TableSource, column: ColumnIndex, row: RowIndex) -> Result<Option<Tick>, String> {
    let end = RowIndex::new(row.get().saturating_add(1));
    let page = source.rows(&[column], row..end).map_err(|error| error.to_string())?;
    Ok(match page.cell(column, 0) {
        Some(Cell::Time(at)) => Some(at),
        _ => None,
    })
}

/// The first and the last row of `picked`.
fn ends(picked: &Picked) -> Option<(RowIndex, RowIndex)> {
    let (first, last) = (picked.rows().first()?, picked.rows().last()?);
    Some((first.start, RowIndex::new(last.end.get().checked_sub(1)?)))
}

/// Follows what is picked in one table.
pub(crate) struct Moments {
    /// What was picked at the last look; `None` before the first, whose picks are no click.
    picked: Option<Picked>,
    reading: Reading<Option<RowTimes>>,
}

impl Moments {
    pub(crate) fn new(reader: Reader) -> Self {
        Self { picked: None, reading: Reading::new(reader) }
    }

    /// When the rows are that were picked in `table` since the last call, once it is read. Never waits; call it once a frame.
    pub(crate) fn poll(&mut self, ctx: &Context, table: &OpenTable) -> Option<RowTimes> {
        let now = Picked::of(ctx, &table.at);
        let is_new = self.picked.as_ref().is_some_and(|before| before.rows() != now.rows());
        if is_new && let (Some((column, clock)), Some((first, last))) = (time_column(&*table.source), ends(&now)) {
            let source = table.source.clone();
            self.reading.ask(move || {
                let first = time_at(&*source, column, first)?;
                let last = time_at(&*source, column, last)?;
                Ok(first.zip(last).map(|(first, last)| RowTimes { clock, first, last }))
            });
        }
        self.picked = Some(now);
        // a row that does not read says so where the rows are shown
        self.reading.poll()?.ok().flatten()
    }
}
