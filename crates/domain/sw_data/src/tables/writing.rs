//! The tables and grids that callers fill, each by the one that made it.

use super::grid::HeldGrid;
use super::held::{Charge, GRID_BYTES_HELD_MAX, GridRoom};
use super::new::{append_error, axes, cells, columns, conditions, quantity};
use super::{Maker, check_new, data_error, open, refused};
use crate::files::locked;
use crate::seen::{Lying, Mark};
use eventfull_core::ClockKey;
use eventfull_dataset::{Columns, DatasetError, NewTable, OpenDataset, TableDraft, TableWriter, Values, list_tables};
use eventfull_store::Store;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api_types::{ActorId, LimitError};
use sw_data_api::{Added, DataError, NewCellsOwned, NewDatasetOwned, NewShapeOwned, PathError, TableError};
use ww_si::units::Item;
use ww_si::{Bytes, Index};

/// Most tables and grids of one project that are filled at once.
pub const TABLES_MAX: usize = 32;

/// Most of them that one connection fills.
pub const TABLES_OF_ONE_MAX: usize = 8;

/// A caller as one that writes: its actor and its connection. Another connection of the same actor is another writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriterId {
    /// Who, for the one that is refused because of it.
    pub actor: ActorId,
    /// Its connection.
    pub connection: u64,
}

/// What connections that went were filling; it ends early as this is dropped.
#[must_use = "dropping it writes to the disk"]
pub struct Gone(Vec<Arc<Slot>>);

impl Gone {
    /// Whether they filled nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for Gone {
    fn drop(&mut self) {
        for slot in &self.0 {
            // the run of a table is closed as its writer is dropped
            *filling(slot) = Filling::Over;
        }
    }
}

/// The tables and grids of one project that callers fill.
///
/// The one that made a table alone adds to it, until it finishes it or [goes](Self::take_gone). A table is at its path from the
/// first moment and read while it grows; when its writer goes, its rows stay and it says that it ended early. A grid is at its
/// path once it is finished; until then its cells are in memory, and they go with the writer.
///
/// A table that is moved while it is filled still takes rows under the path it was made at.
pub struct Tables {
    store: Arc<Store>,
    /// The clock of the session's timeline.
    session: ClockKey,
    open: Mutex<BTreeMap<String, Arc<Slot>>>,
    /// What the grids among them may hold in memory, all together.
    grid_room: Arc<GridRoom>,
}

struct Slot {
    by: WriterId,
    now: Mutex<Filling>,
}

enum Filling {
    /// Its making is under way.
    Making,
    Table(Box<TableWriter>, Columns),
    Grid(HeldGrid),
    /// It was finished, or its writer went.
    Over,
}

impl Filling {
    /// The place of the next cells: the rows of a table, the numbers of a grid.
    fn next(&self) -> Result<Index<Item, u64>, DataError> {
        Ok(Index::new(match self {
            Self::Table(table, _) => table.rows().get(),
            Self::Grid(grid) => grid.len(),
            Self::Making => return Err(DataError::Path { why: PathError::NothingThere }),
            Self::Over => return Err(refused(TableError::Finished)),
        }))
    }

    /// Adds `new` at `has`, the place of the next. The place after them.
    fn add(&mut self, has: Index<Item, u64>, new: &NewCellsOwned) -> Result<Index<Item, u64>, DataError> {
        let rows = has.get();
        Ok(Index::new(match (self, new) {
            (Self::Table(table, columns), NewCellsOwned::Rows(new)) if !new.is_empty() => {
                let cells = cells(columns, new)?;
                table.append(cells).map_err(|error| append_error(&error, columns, rows))?.get()
            }
            (Self::Table(..), NewCellsOwned::Rows(_)) => rows,
            (Self::Grid(grid), NewCellsOwned::Numbers(cells)) => {
                grid.append(cells)?;
                grid.len()
            }
            _ => return Err(refused(TableError::OtherKind)),
        }))
    }
}

/// A table or a grid that was asked for and is right.
enum Planned {
    Table(NewTable),
    Grid(HeldGrid),
}

impl Planned {
    /// Makes it, a table where still that lies which was `seen`; a grid looks as it is written.
    fn make(self, store: &Arc<Store>, seen: Option<Mark>) -> Result<Filling, DataError> {
        match self {
            Self::Table(new) => {
                Lying::check_now(store, &new.path, seen)?;
                let columns = new.columns.clone();
                let table = TableWriter::create(store, new).map_err(|error| append_error(&error, &columns, 0))?;
                Ok(Filling::Table(Box::new(table), columns))
            }
            Self::Grid(grid) => Ok(Filling::Grid(grid.held_to(seen))),
        }
    }
}

/// A table or a grid with all its cells, checked; nothing is written yet.
enum Ready {
    Table(NewTable, Option<Vec<Values>>),
    Grid(HeldGrid),
}

impl Planned {
    /// With `new` as all its cells.
    fn filled(self, new: &NewCellsOwned) -> Result<Ready, DataError> {
        match (self, new) {
            (Self::Table(table), NewCellsOwned::Rows(rows)) => {
                let values = if rows.is_empty() {
                    None
                } else {
                    Some(cells(&table.columns, rows)?)
                };
                Ok(Ready::Table(table, values))
            }
            (Self::Grid(mut grid), NewCellsOwned::Numbers(numbers)) => {
                grid.append(numbers)?;
                grid.check_full()?;
                Ok(Ready::Grid(grid))
            }
            _ => Err(refused(TableError::OtherKind)),
        }
    }
}

impl Ready {
    /// Writes it and lists it, where still that lies at its path which was `seen`.
    fn write(self, store: &Arc<Store>, seen: Option<Mark>) -> Result<(), DataError> {
        match self {
            Self::Table(new, values) => write_listed(store, new, values, seen),
            Self::Grid(grid) => grid.held_to(seen).finish(store),
        }
    }
}

/// Writes the table `new` with `values` as a run that no path names, and lists it once it is whole.
fn write_listed(store: &Arc<Store>, new: NewTable, values: Option<Vec<Values>>, seen: Option<Mark>) -> Result<(), DataError> {
    let (path, columns, note) = (new.path.clone(), new.columns.clone(), new.note.clone());
    let why = |error: DatasetError| append_error(&error, &columns, 0);
    let mut draft = TableDraft::begin(store, new).map_err(why)?;
    if let Some(values) = values {
        draft.append(values).map_err(why)?;
    }
    let whole = draft.whole(note).map_err(why)?;
    Lying::check_now(store, &path, seen)?;
    list_tables(vec![whole]).map(|_entry| ()).map_err(why)
}

fn too_many(max: usize) -> DataError {
    DataError::Limit {
        limit: LimitError::TooMany { max: u32::try_from(max).unwrap_or(u32::MAX) },
    }
}

/// How far `slot` is. A call that panicked while it wrote the table left it half done, so it is over.
fn filling(slot: &Slot) -> MutexGuard<'_, Filling> {
    slot.now.lock().unwrap_or_else(|poisoned| {
        let mut now = poisoned.into_inner();
        *now = Filling::Over;
        now
    })
}

impl Tables {
    /// The tables of the project `store`, whose session keeps its time on the clock `session`.
    #[must_use]
    pub fn new(store: &Arc<Store>, session: ClockKey) -> Self {
        let grid_room = Arc::new(GridRoom::new(GRID_BYTES_HELD_MAX));
        Self {
            store: Arc::clone(store),
            session,
            open: Mutex::default(),
            grid_room,
        }
    }

    /// The same, with grids that hold `max` bytes of cells in place of [GRID_BYTES_HELD_MAX], for a test.
    #[must_use]
    pub fn with_grid_bytes_max(self, max: Bytes<u64>) -> Self {
        Self { grid_room: Arc::new(GridRoom::new(max)), ..self }
    }

    /// Makes the empty table or grid `new`, made by `maker`; only `writer` adds to it.
    ///
    /// The writer may make one again that it is filling, with `replace`: the one before ends early.
    ///
    /// # Errors
    ///
    /// [PathError::Taken] for a path in use without `replace`, [TableError::OtherWriter] for one that is being filled; a
    /// column, an axis or a condition that is refused; [LimitError::TooMany] for more than [TABLES_MAX] at once or
    /// [TABLES_OF_ONE_MAX] of one connection, [PathError::Dropping] in a session that drops its oldest, and for a
    /// grid of more than 2^22 cells; [PathError::Changed] where something else lies there than was `seen`, which a grid tells as
    /// it is finished.
    pub fn create(&self, writer: WriterId, maker: Maker, new: &NewDatasetOwned, seen: Option<Mark>) -> Result<(), DataError> {
        let path = new.path.0.as_str();
        check_new(&self.store, path, new.replace)?;
        // what is asked for is checked before anything there ends early
        let planned = self.plan(writer, maker, new)?;
        let slot = self.take_place(writer, path, new.replace)?;
        let made = planned.make(&self.store, seen);
        let mut now = filling(&slot);
        match made {
            // unless the writer went meanwhile
            Ok(made) if matches!(*now, Filling::Making) => {
                *now = made;
                Ok(())
            }
            Ok(_) => Ok(()),
            Err(error) => {
                *now = Filling::Over;
                drop(now);
                self.forget(path, &slot);
                Err(error)
            }
        }
    }

    /// Makes the table or grid `new` with all of `cells`, made by `maker`, whole: nothing is added after it.
    ///
    /// It is listed once it is written, so where anything is refused nothing is made and what lay at the path stays. A
    /// table that `writer` is filling there ends early, as for [create](Self::create).
    ///
    /// # Errors
    ///
    /// As [create](Self::create), [append](Self::append) and [finish](Self::finish).
    pub fn create_whole(
        &self,
        writer: WriterId,
        maker: Maker,
        new: &NewDatasetOwned,
        cells: &NewCellsOwned,
        seen: Option<Mark>,
    ) -> Result<(), DataError> {
        let path = new.path.0.as_str();
        check_new(&self.store, path, new.replace)?;
        // all of it is checked before anything there ends early
        let ready = self.plan(writer, maker, new)?.filled(cells)?;
        let slot = self.take_place(writer, path, new.replace)?;
        let written = ready.write(&self.store, seen);
        *filling(&slot) = Filling::Over;
        self.forget(path, &slot);
        written
    }

    /// Adds `cells` at the end of what `writer` fills at `path`; `at` is what it believes is there.
    ///
    /// # Errors
    ///
    /// [TableError::NotNext] with what is there, [TableError::OtherWriter], [TableError::Finished] for one that is whole or
    /// ended early, [TableError::Cell] for a cell that does not fit, [TableError::GridsFull] for cells of a grid past
    /// [GRID_BYTES_HELD_MAX]; nothing is added then.
    pub fn append(&self, writer: WriterId, path: &str, at: Option<Index<Item, u64>>, new: &NewCellsOwned) -> Result<Added, DataError> {
        let slot = self.slot(writer, path)?;
        let mut now = filling(&slot);
        let has = now.next()?;
        if at.is_some_and(|at| at != has) {
            return Err(refused(TableError::NotNext { now: has }));
        }
        Ok(Added { now: now.add(has, new)? })
    }

    /// Ends what `writer` fills at `path`: it is whole, and nothing is added after it.
    ///
    /// # Errors
    ///
    /// As [append](Self::append); [TableError::NotNext] for a grid that has not all its cells, which can still be added.
    pub fn finish(&self, writer: WriterId, path: &str) -> Result<(), DataError> {
        let slot = self.slot(writer, path)?;
        let mut now = filling(&slot);
        if let Filling::Grid(grid) = &*now {
            grid.finish(&self.store)?;
        }
        let finished = match core::mem::replace(&mut *now, Filling::Over) {
            Filling::Table(table, _) => table.finish().map(|_entry| ()).map_err(|error| data_error(&error)),
            Filling::Grid(_) => Ok(()),
            Filling::Making => Err(DataError::Path { why: PathError::NothingThere }),
            Filling::Over => Err(refused(TableError::Finished)),
        };
        drop(now);
        self.forget(path, &slot);
        finished
    }

    /// Whether these are the tables of the project `store`.
    #[must_use]
    pub fn is_of(&self, store: &Arc<Store>) -> bool {
        Arc::ptr_eq(&self.store, store)
    }

    /// Lets go of what the connections fill that are not `there` any more. Each table ends early as the answer is dropped,
    /// which waits for the disk.
    pub fn take_gone(&self, there: impl Fn(u64) -> bool) -> Gone {
        let mut open = locked(&self.open);
        Gone(open.extract_if(.., |_, slot| !there(slot.by.connection)).map(|(_, slot)| slot).collect())
    }

    /// The path for `writer` to fill; what it filled there before ends early.
    fn take_place(&self, writer: WriterId, path: &str, replace: bool) -> Result<Arc<Slot>, DataError> {
        let slot = Arc::new(Slot { by: writer, now: Mutex::new(Filling::Making) });
        let before = {
            let mut open = locked(&self.open);
            match open.get(path) {
                Some(other) if other.by != writer => return Err(refused(TableError::OtherWriter { by: other.by.actor })),
                Some(_) if !replace => return Err(DataError::Path { why: PathError::Taken }),
                None if open.len() >= TABLES_MAX => return Err(too_many(TABLES_MAX)),
                None if open.values().filter(|slot| slot.by.connection == writer.connection).count() >= TABLES_OF_ONE_MAX => {
                    return Err(too_many(TABLES_OF_ONE_MAX));
                }
                _ => open.insert(path.to_owned(), Arc::clone(&slot)),
            }
        };
        if let Some(before) = before {
            *filling(&before) = Filling::Over;
        }
        Ok(slot)
    }

    /// What `new` asks for, checked; nothing is written yet.
    fn plan(&self, writer: WriterId, maker: Maker, new: &NewDatasetOwned) -> Result<Planned, DataError> {
        let said = (conditions(&new.conditions)?, new.note.as_str().to_owned());
        let path = new.path.0.as_str().to_owned();
        match &new.shape {
            NewShapeOwned::Table { columns: asked } => {
                let columns = columns(asked, self.session)?;
                Ok(Planned::Table(NewTable {
                    path,
                    columns,
                    conditions: said.0,
                    note: said.1,
                    replace: new.replace,
                    by: maker.by,
                    record: maker.record,
                }))
            }
            NewShapeOwned::Grid { axes: asked, quantity: of } => {
                let grid = HeldGrid::new(path, axes(asked)?, quantity(of), said, new.replace, maker)?;
                Ok(Planned::Grid(grid.counted(Charge::new(&self.grid_room, writer))))
            }
            NewShapeOwned::Unknown(_) => Err(refused(TableError::OtherKind)),
        }
    }

    /// What `writer` fills at `path`; else why there is nothing it may add to.
    fn slot(&self, writer: WriterId, path: &str) -> Result<Arc<Slot>, DataError> {
        if let Some(slot) = locked(&self.open).get(path) {
            return if slot.by == writer {
                Ok(Arc::clone(slot))
            } else {
                Err(refused(TableError::OtherWriter { by: slot.by.actor }))
            };
        }
        match open(&self.store, path)? {
            OpenDataset::Table(_) | OpenDataset::Grid(_) => Err(refused(TableError::Finished)),
        }
    }

    /// Lets the path go, unless another took it.
    fn forget(&self, path: &str, slot: &Arc<Slot>) {
        let mut open = locked(&self.open);
        if open.get(path).is_some_and(|there| Arc::ptr_eq(there, slot)) {
            open.remove(path);
        }
    }
}
