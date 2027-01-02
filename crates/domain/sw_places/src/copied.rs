//! One entry copied from a project file into another, or a file into one.

use crate::error::{disk, path};
use crate::seconds::Seconds;
use core::fmt;
use core::ops::ControlFlow;
use eventfull_core::{ClockKey, PathContentOwned, RunId, TypedItemOwned};
use eventfull_dataset::stored::{DatasetOwned, StoredLimitOwned};
use eventfull_dataset::{
    CellBox, DatasetError, GridSource as _, NewGrid, OpenDataset, Parts, ReadPart, StoredCells, StoredRows, TableSource as _,
};
use eventfull_store::Store;
use std::sync::Arc;
use sw_data::edit;
use sw_data::files::FileWriter;
use sw_data::import::SinkError;
use sw_data::seen::{Lying, Mark};
use sw_data::tables::{Place, StoreSink, data_error, open, write_grid_held, write_table};
use sw_data_api::{ColumnNameOwned, DataError, DiskError, EntryChangeOwned, LimitOwned, PathError};
use sw_items::ITEMS_CRATE;
use sw_items::table_source::TABLE_SOURCE_PATH;
use sw_session_clock::ClockPlace;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

pub use sw_data::tables::Maker;

/// Why entries are not copied, or not all of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotCopied {
    /// It was stopped.
    Stopped,
    /// This entry is refused.
    Refused {
        /// Its path.
        path: String,
        /// Why.
        why: DataError,
        /// So many before it are copied.
        before: usize,
    },
}

impl fmt::Display for NotCopied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stopped => f.write_str("it was stopped"),
            Self::Refused { path, why, before } => {
                write!(f, "{path:?} is not copied: {why}")?;
                if *before > 0 {
                    write!(f, "; {before} before it are")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for NotCopied {}

/// Why one entry is not copied.
#[derive(Debug)]
pub(crate) enum Not {
    Stopped,
    Why(DataError),
}

impl From<DataError> for Not {
    fn from(why: DataError) -> Self {
        Self::Why(why)
    }
}

/// How much more the drive may take.
#[derive(Clone)]
pub struct Room {
    /// What stays free.
    pub keep: Bytes<u64>,
    /// The bytes free now; `None` where the system does not say.
    pub free: Arc<dyn Fn() -> Option<Bytes<u64>> + Send + Sync>,
}

impl fmt::Debug for Room {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Room").field("keep", &self.keep).finish_non_exhaustive()
    }
}

impl Room {
    /// Refuses `adds` more bytes that would leave less than what stays free.
    pub(crate) fn check(&self, adds: Bytes<u64>) -> Result<(), DataError> {
        sw_data::disk::room((self.free)(), self.keep, adds)
    }

    fn left(&self) -> Option<Bytes<u64>> {
        (self.free)().map(|free| Bytes::new(free.get().saturating_sub(self.keep.get())))
    }

    /// `error` of a table on its way in.
    fn refusal(&self, error: SinkError) -> DataError {
        match error {
            SinkError::Full { .. } => disk(DiskError::NoRoom { keep: self.keep }),
            SinkError::Refused(error) => data_error(&error),
            SinkError::Failed(error) => error.downcast_ref::<DataError>().copied().unwrap_or(disk(DiskError::Io)),
        }
    }
}

/// Where a copy goes.
pub(crate) struct Target<'a> {
    pub(crate) store: &'a Arc<Store>,
    pub(crate) path: &'a str,
    pub(crate) replace: bool,
    /// What it takes the place of alone; `None` for whatever lies there.
    pub(crate) seen: Option<Mark>,
    pub(crate) maker: Maker,
    pub(crate) room: &'a Room,
}

/// Where a clock of the project that is copied from sits on the session's.
pub(crate) type PlaceOf<'a> = &'a dyn Fn(ClockKey) -> Option<ClockPlace>;

/// Asked now and then whether the copy goes on.
pub(crate) type Go<'a> = &'a mut dyn FnMut() -> ControlFlow<()>;

/// A table or a grid of a project, as it lay there when this was made.
pub(crate) struct Dataset {
    data: OpenDataset,
    note: String,
    limits: Vec<StoredLimitOwned>,
    /// The name of the file it was read from.
    file: Option<TypedItemOwned>,
}

impl Dataset {
    /// The one at `at` of `from`.
    pub(crate) fn of(from: &Store, at: &str) -> Result<Self, DataError> {
        let data = open(from, at)?;
        let (run, note, limits) = match described(from, at)? {
            DatasetOwned::Table(table) => (table.run, table.note, table.limits),
            DatasetOwned::Grid(grid) => (grid.run, grid.note, Vec::new()),
            DatasetOwned::Unknown(_) => return Err(DataError::Damaged),
        };
        Ok(Self { data, note, limits, file: source_item(from, run) })
    }

    /// Copies its cells, conditions, limits and note, and the name of its file. Times become numbers in s. Nothing is at the
    /// target where it is refused or stopped.
    pub(crate) fn copy(&self, mut to: Target<'_>, place_of: PlaceOf<'_>, go: Go<'_>) -> Result<(), Not> {
        to.maker.record.application.clone_from(&self.file);
        let note = self.note.clone();
        match &self.data {
            OpenDataset::Table(rows) => table(rows, (note, &self.limits), to, place_of, go),
            OpenDataset::Grid(quantities) => grid(quantities, note, to, go),
        }
    }
}

/// Copies the table `rows` with its `note` and its `limits`.
fn table(
    rows: &StoredRows,
    (note, limits): (String, &[StoredLimitOwned]),
    to: Target<'_>,
    place_of: PlaceOf<'_>,
    go: Go<'_>,
) -> Result<(), Not> {
    let table = Seconds::new(rows, place_of).map_err(|error| data_error(&error))?;
    let place = Place {
        path: to.path.to_owned(),
        conditions: rows.conditions().clone(),
        note,
        replace: to.replace,
    };
    let (room, by) = (to.room.clone(), to.maker.by);
    let sink = StoreSink::new(to.store, place, to.maker).held_to(to.seen).with_room(move || Ok(room.left()));
    let written = write_table(sink, &table, &mut |_rows| go()).map_err(|error| to.room.refusal(error))?;
    let Some(written) = written else {
        return Err(Not::Stopped);
    };
    if !limits.is_empty() {
        // looked at first: they are for this table alone, not for one that came to its place since
        let ours = Lying::at(to.store, &[to.path]).mark;
        if !matches!(described(to.store, to.path)?, DatasetOwned::Table(there) if there.run == written.run) {
            return Err(path(PathError::Changed).into());
        }
        edit::set(to.store, by, (to.path, Some(ours)), &limited(limits))?;
    }
    Ok(())
}

/// What the project says of the table or the grid at `at`.
fn described(store: &Store, at: &str) -> Result<DatasetOwned, DataError> {
    let value = store.path_value(at).ok_or(path(PathError::NothingThere))?;
    let PathContentOwned::Typed(item) = &value.content else {
        return Err(DataError::Damaged);
    };
    DatasetOwned::from_item(item).map_err(|error| data_error(&error))
}

/// The name of the file that the table of `run` was read from, as its run keeps it. Nothing else a stranger's run says goes along.
fn source_item(store: &Store, run: RunId) -> Option<TypedItemOwned> {
    let said = store.run_record(run).ok()?.application?;
    (said.ty.krate.crate_id == ITEMS_CRATE && said.ty.path == TABLE_SOURCE_PATH).then_some(said)
}

/// The change that says `limits`.
fn limited(limits: &[StoredLimitOwned]) -> EntryChangeOwned {
    let limit = |one: &StoredLimitOwned| {
        Some(LimitOwned {
            column: ColumnNameOwned(MaxLen::new(one.column.clone()).ok()?),
            lower: one.lower,
            upper: one.upper,
        })
    };
    EntryChangeOwned {
        path: None,
        note: None,
        conditions: None,
        limits: MaxLen::new(limits.iter().filter_map(limit).collect()).ok(),
    }
}

/// Copies the grid whose cells `quantities` say.
fn grid(quantities: &[StoredCells], note: String, to: Target<'_>, go: Go<'_>) -> Result<(), Not> {
    let first = quantities.first().ok_or(DataError::Damaged)?;
    let numbers = |cells: &StoredCells| if cells.parts() == Parts::Complex { 2 } else { 1 };
    let cells = CellBox::all(first.axes()).count().get();
    let each: u64 = quantities.iter().map(numbers).sum();
    to.room.check(Bytes::new(cells.saturating_mul(each).saturating_mul(8)))?;
    let new = NewGrid {
        path: to.path.to_owned(),
        replace: to.replace,
        axes: first.axes().to_vec(),
        quantities: quantities.iter().map(|one| (one.quantity().clone(), one.parts())).collect(),
        conditions: first.conditions().clone(),
        note,
        by: to.maker.by,
        record: to.maker.record,
    };
    let mut is_stopped = false;
    let written = write_grid_held(to.store, new, to.seen, |at, asked| {
        is_stopped = go().is_break();
        let one = quantities.get(at).filter(|_| !is_stopped);
        let one = one.ok_or_else(|| DatasetError::Damaged("it was stopped".to_owned()))?;
        cells_of(one, asked)
    });
    match written {
        Err(_) if is_stopped => Err(Not::Stopped),
        written => written.map_err(Not::Why),
    }
}

/// The numbers of the cells `asked`, two for each of a complex quantity.
fn cells_of(one: &StoredCells, asked: &CellBox) -> Result<Vec<f64>, DatasetError> {
    let first = one.cells(asked, ReadPart::First)?;
    if one.parts() == Parts::One {
        return Ok(first);
    }
    let second = one.cells(asked, ReadPart::Imaginary)?;
    Ok(first.into_iter().zip(second).flat_map(|(real, imaginary)| [real, imaginary]).collect())
}

/// Copies the file that `next` gives part by part, `size` bytes long.
pub(crate) fn file(
    size: Bytes<u64>,
    next: &mut dyn FnMut(Bytes<u64>) -> Result<Option<Vec<u8>>, DataError>,
    to: Target<'_>,
    go: Go<'_>,
) -> Result<(), Not> {
    to.room.check(size)?;
    let mut writer = FileWriter::begin(to.store, to.path, to.replace)?;
    while let Some(part) = next(writer.written())? {
        if go().is_break() {
            return Err(Not::Stopped);
        }
        writer.write(&part)?;
    }
    if writer.written() != size {
        return Err(path(PathError::Changed).into());
    }
    writer.finish(to.maker.by, to.seen)?;
    Ok(())
}
