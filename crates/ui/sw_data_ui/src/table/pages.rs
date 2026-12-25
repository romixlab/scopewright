//! The rows that were read: the pages in view, one on each side, and a few more.

use super::form::{Form, whole_shown};
use crate::open::OpenTable;
use crate::reading::{Reader, Reading};
use eventfull_dataset::{Cell, ColumnIndex, DatasetError, Page, RowCount, RowIndex, TableSource};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

/// The rows of a page: what one read gives.
pub(super) const PAGE_ROWS: u64 = 128;
/// The most pages kept; the ones furthest from the view go first.
const PAGES_KEPT_MAX: usize = 8;

/// What a read asked for: the columns `columns` of the rows `rows`, all of one page.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    /// Which page it is, 0 the first.
    number: u64,
    rows: Range<RowIndex>,
    columns: Vec<ColumnIndex>,
}

impl Asked {
    /// The page `number` of a table of `count` rows, as far as it goes now.
    fn new(number: u64, count: RowCount, columns: &[ColumnIndex]) -> Self {
        let start = number.saturating_mul(PAGE_ROWS);
        let end = start.saturating_add(PAGE_ROWS).min(count.get());
        Self {
            number,
            rows: RowIndex::new(start)..RowIndex::new(end),
            columns: columns.to_vec(),
        }
    }

    /// Whether what was read for this holds all that `other` asks for.
    fn covers(&self, other: &Self) -> bool {
        self.rows.end >= other.rows.end && other.columns.iter().all(|column| self.columns.contains(column))
    }

    /// Reads it; on a thread, never in a frame.
    fn read(self, source: &dyn TableSource) -> Result<Held, DatasetError> {
        let page = source.rows(&self.columns, self.rows.clone())?;
        let wanted = self.rows.end.get() - self.rows.start.get();
        // They rise, so with the right ends and the right number none is missing between them.
        let ends = (page.row(0), page.len().checked_sub(1).and_then(|last| page.row(last)));
        let are_right =
            page.len() as u64 == wanted && ends == (Some(self.rows.start), Some(RowIndex::new(self.rows.end.get().saturating_sub(1))));
        if !are_right {
            return Err(DatasetError::Damaged(format!("{wanted} rows were asked for and {} came", page.len())));
        }
        let form_of = |&column: &ColumnIndex| {
            let mut form = Form::default();
            (0..page.len()).filter_map(|at| page.cell(column, at)).for_each(|cell| form.see(cell));
            (column, form)
        };
        let forms = self.columns.iter().map(form_of).collect();
        Ok(Held { asked: self, page, forms })
    }
}

/// A page that was read, and the room its cells need.
struct Held {
    asked: Asked,
    page: Page,
    forms: Vec<(ColumnIndex, Form)>,
}

/// The pages of one table.
pub(super) struct Pages {
    source: Arc<dyn TableSource>,
    reading: Reading<Held>,
    /// What runs now.
    asked: Option<Asked>,
    kept: BTreeMap<u64, Held>,
    /// The pages around the view that could not be read, and why. None is read again until someone asks for it, or
    /// comes back to it.
    failed: BTreeMap<u64, (Asked, String)>,
    /// How each column is written, from every page read so far.
    forms: BTreeMap<u32, Form>,
}

impl Pages {
    /// The pages of `table`, none read yet.
    pub(super) fn new(reader: Reader, table: &OpenTable) -> Self {
        Self {
            source: Arc::clone(&table.source),
            reading: Reading::new(reader),
            asked: None,
            kept: BTreeMap::new(),
            failed: BTreeMap::new(),
            forms: BTreeMap::new(),
        }
    }

    /// Takes what was read since the last frame. Never waits.
    pub(super) fn poll(&mut self) {
        let Some(answer) = self.reading.poll() else {
            return;
        };
        let asked = self.asked.take();
        match (answer, asked) {
            (Ok(held), _) => {
                for (column, form) in &held.forms {
                    self.forms.entry(column.get()).or_default().join(*form);
                }
                self.failed.remove(&held.asked.number);
                self.kept.insert(held.asked.number, held);
            }
            (Err(why), Some(asked)) => {
                self.failed.insert(asked.number, (asked, why));
            }
            (Err(_), None) => debug_assert!(false, "a read that nothing asked for"),
        }
    }

    /// Reads what is missing of `columns` in the rows `view` of a table of `count` rows, then in the page on each side:
    /// one page at a time, so of the pages a fast scroll passes only a few are read.
    pub(super) fn want(&mut self, view: &Range<RowIndex>, count: RowCount, columns: &[ColumnIndex]) {
        if view.start >= view.end || columns.is_empty() {
            return;
        }
        let first = view.start.get() / PAGE_ROWS;
        let last = view.end.get().saturating_sub(1) / PAGE_ROWS;
        self.drop_far(first, last);
        self.failed
            .retain(|&number, _| (first.saturating_sub(1)..=last.saturating_add(1)).contains(&number));
        if self.reading.is_reading() {
            return;
        }
        let after = last.saturating_add(1);
        let is_there = after.saturating_mul(PAGE_ROWS) < count.get();
        let around = is_there.then_some(after).into_iter().chain(first.checked_sub(1));
        let mut wanted = (first..=last).chain(around).map(|number| Asked::new(number, count, columns));
        let Some(asked) = wanted.find(|asked| self.is_missing(asked)) else {
            return;
        };
        self.asked = Some(asked.clone());
        let source = Arc::clone(&self.source);
        self.reading.ask(move || asked.read(&*source).map_err(|error| error.to_string()));
    }

    /// The cell of `column` in `row`; `None` while it is not read.
    pub(super) fn cell(&self, column: ColumnIndex, row: RowIndex) -> Option<Cell<'_>> {
        let held = self.kept.get(&(row.get() / PAGE_ROWS))?;
        let at = usize::try_from(row.get() % PAGE_ROWS).ok()?;
        held.page.cell(column, at)
    }

    /// How the cells of `column` are written.
    pub(super) fn form(&self, column: ColumnIndex) -> Form {
        self.forms.get(&column.get()).copied().unwrap_or_default()
    }

    /// Why some of the rows `view` could not be read, for the person.
    pub(super) fn failure(&self, view: &Range<RowIndex>) -> Option<String> {
        let is_in_view = |asked: &Asked| asked.rows.start < view.end && view.start < asked.rows.end;
        let (asked, why) = self.failed.values().find(|(asked, _)| is_in_view(asked))?;
        let last = asked.rows.end.get().saturating_sub(1);
        Some(format!("Rows {} to {last} can't be read: {}", asked.rows.start.get(), whole_shown(Cell::Text(why))))
    }

    /// Reads again what could not be read.
    pub(super) fn retry(&mut self) {
        self.failed.clear();
    }

    fn is_missing(&self, asked: &Asked) -> bool {
        let is_kept = self.kept.get(&asked.number).is_some_and(|held| held.asked.covers(asked));
        let has_failed = self.failed.get(&asked.number).is_some_and(|(failed, _)| failed.covers(asked));
        !is_kept && !has_failed
    }

    /// Lets go of the pages furthest from the pages `first` to `last` until few enough are kept.
    fn drop_far(&mut self, first: u64, last: u64) {
        while self.kept.len() > PAGES_KEPT_MAX {
            let away = |number: u64| first.saturating_sub(number).max(number.saturating_sub(last));
            let Some(furthest) = self.kept.keys().copied().max_by_key(|&number| away(number)) else {
                return;
            };
            self.kept.remove(&furthest);
        }
    }
}
