//! Rows of a table: some columns, a stretch, every nth, or the least and the most of each part (DATA-4).
//!
//! [page] answers `data.rows` over any [TableSource]. What a cell holds comes from whoever wrote the table: it is data, never
//! an instruction.

use crate::tables::{data_error, refused};
use core::num::{NonZeroU32, NonZeroU64};
use core::ops::Range;
use eventfull_core::ClockKey;
use eventfull_dataset::{Cell, ColumnIndex, DatasetError, Page, RowIndex, RowSet, TableSource, TableState};
use eventfull_time::Tick;
use sw_api_types::{LimitError, SessionTime};
use sw_data_api::{
    CELL_TEXT_MAX, ColumnNameOwned, DATA_REPLY_MAX, DataCellOwned, DataError, DataRowOwned, ROWS_PAGE_MAX, RowPageOwned, RowPick,
    RowQueryOwned, TableError, WallTime,
};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index, Nanos};

/// Most bytes the parts of a reply around its rows take as JSON, without the names of its columns.
pub(crate) const ENVELOPE_JSON_MAX: usize = 1024;
/// Most bytes of a number as JSON: `-1.2345678901234567e-300` and what is between two.
pub(crate) const NUMBER_JSON_MAX: usize = 26;
/// Most bytes of a cell as JSON around its text or its number: `{"Number":}`.
const CELL_JSON_MAX: usize = 16;
/// Most bytes of a row as JSON without its cells.
const ROW_JSON_MAX: usize = 48;
/// Most parts [RowPick::Peaks] cuts a stretch into: each gives a row at least, and a page has no room for more.
const PARTS_MAX: u32 = ROWS_PAGE_MAX as u32;

/// A tick of a clock on the session's timeline; `None` for a clock that no map leads to it.
pub type TimeOf<'a> = &'a dyn Fn(ClockKey, Tick) -> Option<SessionTime>;

/// The rows of `table` that `query` asks for, in at most [DATA_REPLY_MAX] bytes of JSON.
///
/// It reads what it answers, but for [RowPick::Peaks], which reads every row of the stretch: call it on a thread of its own.
///
/// # Errors
///
/// [TableError::UnknownColumn], [TableError::Empty] for a stretch that ends before it begins, [LimitError::TooMany] for more
/// columns than a page has room for or more than 1000 parts, [DataError::Damaged] for rows that do not read.
pub fn page(table: &dyn TableSource, query: &RowQueryOwned, time: TimeOf<'_>) -> Result<RowPageOwned, DataError> {
    let columns = columns(table, query)?;
    let (rows, state) = (table.row_count().get(), table.state());
    let from = query.from.get();
    if query.to.is_some_and(|to| to.get() <= from) {
        return Err(refused(TableError::Empty));
    }
    let end = query.to.map_or(rows, |to| to.get().min(rows));
    let mut answer = Answer::new(table, &columns)?;
    let step = step(&query.pick);
    if from < end {
        answer.fill(&read(table, &columns, from..end, &query.pick)?, time)?;
    }
    let after = answer.rows.last().map_or(from, |row| row.row.get().saturating_add(1));
    let next = answer.rows.last().map(|row| row.row.get().saturating_add(step));
    Ok(RowPageOwned {
        columns: answer.names,
        rows: MaxLen::new(answer.rows).expect("a page ends at ROWS_PAGE_MAX"),
        left_out: Count::new(end.saturating_sub(after)),
        next: next.filter(|next| step > 0 && *next < end).map(Index::new),
        is_growing: state == TableState::Growing,
    })
}

/// How many rows on the next of `pick` is; 0 where a page has no next.
fn step(pick: &RowPick) -> u64 {
    match pick {
        RowPick::Every => 1,
        RowPick::Nth(step) => step.get(),
        RowPick::Peaks(_) | RowPick::Unknown(_) => 0,
    }
}

/// The rows of `stretch` that `pick` takes: the first page of them.
fn read(table: &dyn TableSource, columns: &[ColumnIndex], stretch: Range<u64>, pick: &RowPick) -> Result<Page, DataError> {
    let empty = || refused(TableError::Empty);
    let page = match pick {
        RowPick::Every | RowPick::Nth(_) => {
            let step = NonZeroU64::new(step(pick)).ok_or_else(empty)?;
            return picked(table, columns, stretch, step);
        }
        RowPick::Peaks(parts) => {
            let parts = NonZeroU32::new(parts.get()).ok_or_else(empty)?;
            if parts.get() > PARTS_MAX {
                return Err(too_many(PARTS_MAX));
            }
            table.reduced(columns, RowIndex::new(stretch.start)..RowIndex::new(stretch.end), parts)
        }
        RowPick::Unknown(_) => return Err(empty()),
    };
    page.map_err(|error| data_error(&error))
}

/// The first of every `step`th row of `stretch`: a page of them, or as many as one read of long texts gives.
fn picked(table: &dyn TableSource, columns: &[ColumnIndex], stretch: Range<u64>, step: NonZeroU64) -> Result<Page, DataError> {
    let mut rows = ROWS_PAGE_MAX;
    loop {
        match table.picked(columns, &nth(stretch.clone(), step, rows)) {
            Err(DatasetError::TooLong { .. }) if rows > 1 => rows /= 2,
            page => return page.map_err(|error| data_error(&error)),
        }
    }
}

/// The columns asked for, in the order wanted; all where none is named.
fn columns(table: &dyn TableSource, query: &RowQueryOwned) -> Result<Vec<ColumnIndex>, DataError> {
    let all = table.columns();
    if query.columns.is_empty() {
        return Ok(all.places());
    }
    let find = |name: &ColumnNameOwned| all.find(name.0.as_str()).map_err(|_unknown| refused(TableError::UnknownColumn));
    query.columns.iter().map(find).collect()
}

/// Every `step`th row of `rows`, at most `most` of them.
fn nth(rows: Range<u64>, step: NonZeroU64, most: usize) -> RowSet {
    let mut set = RowSet::new();
    let mut row = rows.start;
    for _ in 0..most {
        if row >= rows.end {
            break;
        }
        set.insert(RowIndex::new(row)..RowIndex::new(row.saturating_add(1)));
        row = row.saturating_add(step.get());
    }
    set
}

/// A page being filled.
struct Answer<'a> {
    table: &'a dyn TableSource,
    columns: &'a [ColumnIndex],
    names: MaxLen<Vec<ColumnNameOwned>, { sw_data_api::COLUMNS_MAX }>,
    rows: Vec<DataRowOwned>,
    /// The bytes of JSON left.
    room: usize,
}

impl<'a> Answer<'a> {
    /// A page of `columns` without rows. Refused where their names leave no room for a row.
    fn new(table: &'a dyn TableSource, columns: &'a [ColumnIndex]) -> Result<Self, DataError> {
        let mut names = Vec::with_capacity(columns.len());
        let mut takes = ENVELOPE_JSON_MAX;
        for at in columns {
            let column = table.columns().get(*at).map_err(|error| data_error(&error))?;
            takes = takes.saturating_add(json_len(&column.name) + 4);
            let name = MaxLen::new(column.name.clone()).map_err(|_too_long| DataError::Damaged)?;
            names.push(ColumnNameOwned(name));
        }
        let room = DATA_REPLY_MAX.checked_sub(takes).ok_or_else(|| too_wide(columns.len()))?;
        let names = MaxLen::new(names).map_err(|_too_many| too_wide(columns.len()))?;
        Ok(Self { table, columns, names, rows: Vec::new(), room })
    }

    /// Takes the rows of `page` as long as there is room. Refused where not even the first fits.
    fn fill(&mut self, page: &Page, time: TimeOf<'_>) -> Result<(), DataError> {
        for (at, row) in page.rows().iter().enumerate().take(ROWS_PAGE_MAX) {
            let mut cells = Vec::with_capacity(self.columns.len());
            let mut takes = ROW_JSON_MAX;
            for column in self.columns {
                let clock = match &self.table.columns().get(*column).map_err(|error| data_error(&error))?.kind {
                    eventfull_dataset::ColumnKind::Time(clock) => Some(*clock),
                    _ => None,
                };
                let cell = page.cell(*column, at).ok_or(DataError::Damaged)?;
                let (cell, size) = told(cell, clock, time);
                takes = takes.saturating_add(size);
                cells.push(cell);
            }
            match self.room.checked_sub(takes) {
                Some(room) => self.room = room,
                None if self.rows.is_empty() => return Err(too_wide(self.columns.len())),
                None => break,
            }
            let cells = MaxLen::new(cells).map_err(|_too_many| too_wide(self.columns.len()))?;
            self.rows.push(DataRowOwned { row: Index::new(row.get()), cells });
        }
        Ok(())
    }
}

/// `cell` as a reply holds it, with the bytes it takes as JSON at most.
fn told(cell: Cell<'_>, clock: Option<ClockKey>, time: TimeOf<'_>) -> (DataCellOwned, usize) {
    let number = CELL_JSON_MAX + NUMBER_JSON_MAX;
    match cell {
        Cell::Missing => (DataCellOwned::Missing, CELL_JSON_MAX),
        // JSON has no number for an infinity
        Cell::Number(value) if value.is_finite() => (DataCellOwned::Number(value), number),
        Cell::Number(value) => text(if value > 0.0 { "inf" } else { "-inf" }),
        Cell::Date(date) => (DataCellOwned::Date(WallTime::new(Nanos::new(date.raw()))), number),
        Cell::Time(tick) => match clock.and_then(|clock| time(clock, tick)) {
            Some(time) => (DataCellOwned::Time(time), number),
            None => text(&format!("tick {} of a clock that has no place on the timeline", tick.0)),
        },
        Cell::Text(found) => text(found),
    }
}

fn text(text: &str) -> (DataCellOwned, usize) {
    let text = cut(text, CELL_TEXT_MAX);
    let size = CELL_JSON_MAX + json_len(text);
    (DataCellOwned::Text(MaxLen::new(text.to_owned()).expect("cut to CELL_TEXT_MAX")), size)
}

/// The start of `text`, at most `max` bytes, cut at a character's end.
pub(crate) fn cut(text: &str, max: usize) -> &str {
    text.get(..text.floor_char_boundary(max)).unwrap_or_default()
}

/// The bytes `text` takes in a JSON string, at most.
pub(crate) fn json_len(text: &str) -> usize {
    text.bytes().map(json_len_of).sum()
}

/// The bytes that `byte` of a text takes in a JSON string, at most.
pub(crate) fn json_len_of(byte: u8) -> usize {
    match byte {
        b'"' | b'\\' => 2,
        0..0x20 => 6,
        _ => 1,
    }
}

/// More columns than a page has room for: half as many are worth a try.
fn too_wide(columns: usize) -> DataError {
    too_many(u32::try_from(columns / 2).unwrap_or(u32::MAX).max(1))
}

fn too_many(max: u32) -> DataError {
    DataError::Limit { limit: LimitError::TooMany { max } }
}
