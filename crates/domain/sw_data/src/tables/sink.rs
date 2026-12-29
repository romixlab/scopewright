//! A whole table on its way into a project: of an import, or the result of a chain of steps.

use super::{Maker, check_kept, check_path};
use crate::import::{SinkError, TableSink};
use crate::rows::cut;
use crate::seen::{Lying, Mark};
use core::fmt;
use core::ops::ControlFlow;
use eventfull_core::RunId;
use eventfull_dataset::stored::NOTE_BYTES_MAX;
use eventfull_dataset::{
    Column, ColumnKind, Columns, ConditionValue, Conditions, NewTable, Page, RowCount, TableDraft, TableSource, Values, WholeTable,
    list_tables, scan,
};
use eventfull_reader_api::RestOwned;
use eventfull_store::Store;
use std::sync::Arc;
use sw_import_csv::Report;
use ww_si::Bytes;

/// The last line of a note with no room for all that was said of the table.
const NOT_ALL: &str = "More was said of this table than its note has room for.";

/// Where a table goes, and what is said of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Its path, under `data/`.
    pub path: String,
    /// What holds for all of it.
    pub conditions: Conditions,
    /// Its note.
    pub note: String,
    /// Take the place of what lies there, which stays as an older version. Without it a path in use is refused, when the
    /// table is begun and again when it is listed.
    pub replace: bool,
}

/// A table that is listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAt {
    /// Its path.
    pub path: String,
    /// The run with its cells: what `capture.ask` takes, and what a table made from it names as its source.
    pub run: RunId,
}

/// How much more a table may take, asked before each block.
type Room = Box<dyn FnMut() -> Result<Option<Bytes<u64>>, SinkError> + Send>;

/// The [TableSink] of a project: the rows go into a run of it, and nothing is at the path until the table is listed.
///
/// Dropped before that, its run is hidden: it is never listed, and compacting the project frees its bytes.
pub struct StoreSink {
    store: Arc<Store>,
    place: Place,
    maker: Maker,
    room: Option<Room>,
    seen: Option<Mark>,
    said: Vec<String>,
    /// What listing it writes, at most.
    listing: Bytes<u64>,
    now: Now,
}

/// How far the table is.
enum Now {
    New,
    Taking(TableDraft),
    Whole(WholeTable),
    Listed(RunId),
}

impl fmt::Debug for StoreSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoreSink").field("place", &self.place).finish_non_exhaustive()
    }
}

impl StoreSink {
    /// A sink for one table of `store` at `place`, made by `maker`.
    #[must_use]
    pub fn new(store: &Arc<Store>, place: Place, maker: Maker) -> Self {
        let store = Arc::clone(store);
        Self {
            store,
            place,
            maker,
            room: None,
            seen: None,
            said: Vec::new(),
            listing: Bytes::new(0),
            now: Now::New,
        }
    }

    /// Ends the import with [PathError::Changed](sw_data_api::PathError::Changed) where something else than was `seen` lies at the path as the table is listed.
    #[must_use]
    pub fn held_to(self, seen: Option<Mark>) -> Self {
        Self { seen, ..self }
    }

    /// Ends the import with [SinkError::Full] at a block larger than what `room` answers. Without it only the store refuses.
    #[must_use]
    pub fn with_room(mut self, room: impl FnMut() -> Result<Option<Bytes<u64>>, SinkError> + Send + 'static) -> Self {
        self.room = Some(Box::new(room));
        self
    }

    /// Adds `line` to the note, as [rest](TableSink::rest) does what a module says: before the table is whole.
    pub fn say(&mut self, line: String) {
        self.said.push(line);
    }

    /// About how many bytes [listing](TableSink::list) it writes, once it is whole. One entry of the store holds only so many
    /// ([ENTRY_BYTES_MAX](eventfull_store::project::ENTRY_BYTES_MAX)), so many tables may need several.
    #[must_use]
    pub const fn listing(&self) -> Bytes<u64> {
        self.listing
    }

    /// The note with what was said of the table since, a line each, cut to the most a note holds.
    fn note(&mut self) -> String {
        let mut note = core::mem::take(&mut self.place.note);
        let room = NOTE_BYTES_MAX - NOT_ALL.len() - 1;
        for line in self.said.drain(..) {
            let line = cut(&line, NOTE_BYTES_MAX);
            let has = note.len() + line.len() + 1;
            if has > room {
                note.truncate(note.floor_char_boundary(room));
                push_line(&mut note, NOT_ALL);
                break;
            }
            push_line(&mut note, line);
        }
        note
    }
}

fn push_line(note: &mut String, line: &str) {
    if !note.is_empty() {
        note.push('\n');
    }
    note.push_str(line);
}

/// What listing a table takes beside its texts: its run, its place and the head of the entry.
const LISTING_HEAD: Bytes<u64> = Bytes::new(512);
/// What a column or a condition takes beside its texts.
const LISTING_ITEM: Bytes<u64> = Bytes::new(64);

fn text(text: &str) -> Bytes<u64> {
    Bytes::new(text.len() as u64)
}

/// About what listing a table of `columns` at `place` writes, without its note.
fn listing(place: &Place, columns: &Columns) -> Bytes<u64> {
    let column = |column: &Column| {
        let choices: Vec<Bytes<u64>> = match &column.kind {
            ColumnKind::Choice(choices) => choices.iter().map(|choice| text(choice).saturating_add(LISTING_ITEM)).collect(),
            _ => Vec::new(),
        };
        choices.into_iter().fold(text(&column.title()), Bytes::saturating_add)
    };
    let conditions = place.conditions.iter().map(|condition| {
        let value = match &condition.value {
            ConditionValue::Text(value) => text(value),
            ConditionValue::Number { .. } => LISTING_ITEM,
        };
        text(&condition.name).saturating_add(value)
    });
    let items = columns.iter().map(column).chain(conditions);
    let head = LISTING_HEAD.saturating_add(text(&place.path));
    items.fold(head, |all, item| all.saturating_add(LISTING_ITEM).saturating_add(item))
}

/// A call that comes before the one that has to be first.
fn out_of_turn() -> SinkError {
    SinkError::Failed("the table was not begun, or is whole already".into())
}

impl TableSink for StoreSink {
    type Kept = StoredAt;

    fn begin(&mut self, columns: &Columns) -> Result<(), SinkError> {
        if !matches!(self.now, Now::New) {
            return Err(out_of_turn());
        }
        let checked = check_path(&self.place.path).and_then(|_| check_kept(&self.store));
        checked.map_err(|error| SinkError::Failed(Box::new(error)))?;
        let new = NewTable {
            path: self.place.path.clone(),
            columns: columns.clone(),
            conditions: self.place.conditions.clone(),
            note: self.place.note.clone(),
            replace: self.place.replace,
            by: self.maker.by,
            record: self.maker.record.clone(),
        };
        self.listing = listing(&self.place, columns);
        self.now = Now::Taking(TableDraft::begin(&self.store, new)?);
        Ok(())
    }

    fn room(&mut self) -> Result<Option<Bytes<u64>>, SinkError> {
        self.room.as_mut().map_or(Ok(None), |room| room())
    }

    fn append(&mut self, cells: Vec<Values>) -> Result<(), SinkError> {
        let Now::Taking(draft) = &mut self.now else {
            return Err(out_of_turn());
        };
        draft.append(cells)?;
        Ok(())
    }

    fn rest(&mut self, rest: &RestOwned) -> Result<(), SinkError> {
        let notes = rest.notes.iter().map(|note| note.text.clone());
        let left_out = rest.left_out.iter().map(|left| format!("Left out: {}", left.text));
        self.said.extend(notes.chain(left_out));
        Ok(())
    }

    fn whole(&mut self, _report: &Report) -> Result<(), SinkError> {
        let note = self.note();
        self.listing = self.listing.saturating_add(text(&note));
        match core::mem::replace(&mut self.now, Now::New) {
            Now::Taking(draft) => {
                self.now = Now::Whole(draft.whole(note)?);
                Ok(())
            }
            _ => Err(out_of_turn()),
        }
    }

    fn list(tables: &mut [Self]) -> Result<(), SinkError> {
        let mut whole = Vec::with_capacity(tables.len());
        let mut runs = Vec::with_capacity(tables.len());
        for table in &mut *tables {
            match core::mem::replace(&mut table.now, Now::New) {
                Now::Whole(one) => {
                    runs.push(one.run());
                    whole.push(one);
                }
                _ => return Err(out_of_turn()),
            }
        }
        for table in &*tables {
            let checked = Lying::check_now(&table.store, &table.place.path, table.seen);
            checked.map_err(|error| SinkError::Failed(Box::new(error)))?;
        }
        list_tables(whole)?;
        for (table, run) in tables.iter_mut().zip(runs) {
            table.now = Now::Listed(run);
        }
        Ok(())
    }

    fn kept(self) -> StoredAt {
        let Now::Listed(run) = self.now else {
            unreachable!("only a table that was listed is asked what it is known by");
        };
        StoredAt { path: self.place.path, run }
    }
}

/// Copies the table `from` into `sink` and lists it. `go` is told the rows so far, and [ControlFlow::Break] stops it.
///
/// # Errors
///
/// [SinkError]; nothing is listed then.
///
/// It answers `None` when `go` stopped it.
pub fn write_table(
    mut sink: StoreSink,
    from: &dyn TableSource,
    go: &mut dyn FnMut(RowCount) -> ControlFlow<()>,
) -> Result<Option<StoredAt>, SinkError> {
    if !fill_table(&mut sink, from, go)? {
        return Ok(None);
    }
    StoreSink::list(core::slice::from_mut(&mut sink))?;
    Ok(Some(sink.kept()))
}

/// Copies the table `from` into `sink`, whole and not listed yet: tables that belong together are listed as one step of undo
/// ([TableSink::list]). `go` is told the rows so far; `false` when it stopped the copy.
///
/// # Errors
///
/// [SinkError]; the sink is of no use then.
pub fn fill_table(
    sink: &mut StoreSink,
    from: &dyn TableSource,
    go: &mut dyn FnMut(RowCount) -> ControlFlow<()>,
) -> Result<bool, SinkError> {
    sink.begin(from.columns())?;
    let columns = from.columns().places();
    let mut rows = RowCount::new(0);
    let mut stopped = false;
    let mut put = Ok(());
    scan(from, &columns, from.all_rows(), |page| {
        put = copy(sink, page);
        rows = rows.saturating_add(RowCount::new(page.len() as u64));
        stopped = put.is_ok() && go(rows).is_break();
        if put.is_err() || stopped {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;
    put?;
    if stopped {
        return Ok(false);
    }
    sink.whole(&Report { rows, ..Report::default() })?;
    Ok(true)
}

/// The bytes `values` take at most, but for what the store adds: 8 a cell, and its text.
fn bytes_of(values: &Values) -> u64 {
    let texts = match values {
        Values::Texts(texts) => texts.iter().flatten().map(|text| text.len() as u64).sum(),
        _ => 0,
    };
    (values.len() as u64).saturating_mul(8).saturating_add(texts)
}

/// Adds the rows of `page`, once there is room for their numbers.
fn copy(sink: &mut StoreSink, page: &Page) -> Result<(), SinkError> {
    let cells: Vec<Values> = page.columns().iter().map(|(_, values)| values.clone()).collect();
    let needs = Bytes::new(cells.iter().map(bytes_of).sum());
    if let Some(room) = sink.room()?.filter(|room| *room < needs) {
        return Err(SinkError::Full { needs, room });
    }
    sink.append(cells)
}
