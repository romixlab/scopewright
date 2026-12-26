//! What the cells of an entry hold in short: ranges, and how many rows lie outside a limit.
//!
//! A cell is read once. What was found of a table is kept by its run and goes on where it ended when rows come; so a table
//! that grows is not read again with each look.

use crate::Entries;
use crate::index::Index;
use core::ops::{ControlFlow, Range};
use eventfull_core::RunId;
use eventfull_dataset::stored::StoredLimitOwned;
use eventfull_dataset::{
    CellBox, ColumnFacts, ColumnIndex, DatasetError, GridSource as _, ReadPart, RowCount, RowIndex, StoredCells, StoredRows,
    TableSource as _, Values, scan,
};
use eventfull_store::Store;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Most columns whose facts are kept.
const COLUMNS_KEPT_MAX: usize = 16_384;
/// Most cells read at once.
const CELLS_AT_ONCE: u64 = 1 << 16;

/// What was found of the tables looked at.
#[derive(Default)]
pub(crate) struct Kept {
    columns: BTreeMap<(RunId, u32), ColumnFacts>,
    outside: BTreeMap<RunId, Outside>,
}

/// How many of the first `rows` rows of a table lie outside its `limits`.
#[derive(Clone)]
struct Outside {
    limits: Vec<StoredLimitOwned>,
    rows: RowCount,
    count: RowCount,
}

impl Kept {
    /// Forgets the runs that no entry of `index` names.
    pub(crate) fn keep(&mut self, index: &Index) {
        if self.columns.is_empty() && self.outside.is_empty() {
            return;
        }
        let named: BTreeSet<RunId> = index.iter().filter_map(|(_, known)| known.run).collect();
        self.columns.retain(|(run, _), _| named.contains(run));
        self.outside.retain(|run, _| named.contains(run));
    }
}

/// What the columns of one table hold.
pub(crate) struct Ranges<'a> {
    entries: &'a Entries,
    store: &'a Arc<Store>,
    rows: &'a StoredRows,
    run: RunId,
}

impl<'a> Ranges<'a> {
    pub(crate) fn new(entries: &'a Entries, store: &'a Arc<Store>, rows: &'a StoredRows) -> Self {
        Self { entries, store, rows, run: rows.description().run }
    }

    /// The rows after the first `seen`.
    fn after(&self, seen: RowCount) -> Range<RowIndex> {
        RowIndex::new(seen.get())..RowIndex::new(self.rows.row_count().get())
    }

    /// What the column at `at` holds now.
    pub(crate) fn of(&self, at: ColumnIndex) -> Result<ColumnFacts, DatasetError> {
        let key = (self.run, at.get());
        let mut facts = self.entries.with(self.store, |held| held.kept.columns.get(&key).copied()).unwrap_or_default();
        if facts.rows < self.rows.row_count() {
            scan(self.rows, &[at], self.after(facts.rows), |page| {
                page.columns().iter().for_each(|(_, values)| facts.add(values));
                ControlFlow::Continue(())
            })?;
            self.entries.with(self.store, |held| {
                if held.kept.columns.len() >= COLUMNS_KEPT_MAX {
                    held.kept.columns.clear();
                }
                held.kept.columns.insert(key, facts)
            });
        }
        Ok(facts)
    }

    /// How many rows lie outside one of `limits`. A limit of a column that is not there, or holds no numbers, bounds nothing.
    pub(crate) fn outside(&self, limits: &[StoredLimitOwned]) -> Result<RowCount, DatasetError> {
        let bounds: Vec<_> = limits
            .iter()
            .filter_map(|limit| Some((self.rows.columns().find_number(&limit.column).ok()?, limit)))
            .collect();
        if bounds.is_empty() {
            return Ok(RowCount::new(0));
        }
        let kept = self.entries.with(self.store, |held| held.kept.outside.get(&self.run).cloned());
        let mut found = kept.filter(|kept| kept.limits == limits).unwrap_or_else(|| Outside {
            limits: limits.to_vec(),
            rows: RowCount::new(0),
            count: RowCount::new(0),
        });
        if found.rows < self.rows.row_count() {
            let columns: Vec<ColumnIndex> = bounds.iter().map(|(at, _)| *at).collect();
            let mut count = 0_u64;
            scan(self.rows, &columns, self.after(found.rows), |page| {
                let numbers: Vec<_> = bounds.iter().filter_map(|(at, limit)| Some((page.numbers(*at)?, *limit))).collect();
                let is_out =
                    |row: &usize| numbers.iter().any(|(cells, limit)| cells.get(*row).is_some_and(|cell| is_outside(*cell, limit)));
                count = count.saturating_add((0..page.rows().len()).filter(is_out).count() as u64);
                ControlFlow::Continue(())
            })?;
            found.count += RowCount::new(count);
            found.rows = self.rows.row_count();
            self.entries.with(self.store, |held| held.kept.outside.insert(self.run, found.clone()));
        }
        Ok(found.count)
    }
}

/// Whether `cell` lies outside `limit`; a missing one, NaN, does not.
fn is_outside(cell: f64, limit: &StoredLimitOwned) -> bool {
    limit.lower.is_some_and(|lower| cell < lower) || limit.upper.is_some_and(|upper| cell > upper)
}

/// What the cells of a grid of one number a cell hold.
pub(crate) fn grid_facts(cells: &StoredCells) -> Result<ColumnFacts, DatasetError> {
    let mut facts = ColumnFacts::default();
    let mut left: Vec<Vec<Range<u32>>> = vec![cells.axes().iter().map(|axis| 0..axis.count()).collect()];
    while let Some(part) = left.pop() {
        let asked = CellBox::new(part.clone());
        if asked.count().get() <= CELLS_AT_ONCE {
            facts.add(&Values::Numbers(cells.cells(&asked, ReadPart::First)?));
            continue;
        }
        // halved along its longest axis until it is small enough
        let Some(axis) = (0..part.len()).max_by_key(|axis| part[*axis].len()) else {
            break;
        };
        let (mut low, mut high) = (part.clone(), part);
        let middle = low[axis].start + (low[axis].end - low[axis].start) / 2;
        low[axis].end = middle;
        high[axis].start = middle;
        left.extend([high, low]);
    }
    Ok(facts)
}
