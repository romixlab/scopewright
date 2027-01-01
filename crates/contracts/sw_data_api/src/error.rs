//! Why a command on data failed.

use sw_api_types::{ActorId, LimitError, LookupError};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Bytes, Index};

/// Why a path is refused.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32, display)]
pub enum PathError {
    /// Nothing lies at that path; `data.list` lists what does.
    NothingThere,
    /// Something lies at that path. `replace` takes its place, and it stays as an older version.
    Taken,
    /// That is no path of an entry: files/, data/, scripts/ or settings/, then folders and a name with / between, 1024
    /// bytes in all.
    #[display(
        "That is no path of an entry: files/, data/, scripts/ or settings/, then folders and a name with / between, 1024 bytes in all."
    )]
    Malformed,
    /// That command takes an entry of another root: a table lies under data/, a file under files/.
    WrongRoot,
    /// The project has as many entries as the setting data.paths_max allows.
    TooMany,
    /// The place is only read.
    ReadOnly,
    /// No place of that name is attached, or its drive is not here; `data.places` lists them.
    NoPlace,
    /// The session keeps its data in memory and drops the oldest, so it keeps no entry: `session.project.spill` moves it to
    /// disk, or save the project.
    #[display(
        "The session keeps its data in memory and drops the oldest, so it keeps no entry: `session.project.spill` moves it to disk, or save the project."
    )]
    Dropping,
    /// What lies there changed since the person was asked; call again.
    Changed,
}

/// Why a table, a grid or a cell is refused.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32, display)]
pub enum TableError {
    /// The entry is of another kind: a table has rows, a grid cells, a file bytes.
    OtherKind,
    /// The table or grid was finished; make a new one, or replace it.
    Finished,
    /// Another caller, {by:?}, writes it. One at a time adds to a table.
    OtherWriter {
        /// Who.
        by: ActorId,
    },
    /// The next append begins at {now:?}, as so much is there: an append before this one arrived.
    NotNext {
        /// What `at` takes.
        now: Index<Item, u64>,
    },
    /// Column {column:?}, 0 the first, is refused: its name is empty, too long or there twice, or its role names no other
    /// column.
    #[display("Column {column:?}, 0 the first, is refused: its name is empty, too long or there twice, or its role names no other column.")]
    Column {
        /// The column.
        column: Index<Item, u32>,
    },
    /// Cell {cell:?} of row {row:?} of the call, 0 the first, does not fit its column, or the row has another number of
    /// cells.
    #[display("Cell {cell:?} of row {row:?} of the call, 0 the first, does not fit its column, or the row has another number of cells.")]
    Cell {
        /// The row in the call.
        row: Index<Item, u32>,
        /// The cell in the row.
        cell: Index<Item, u32>,
    },
    /// The table has no column of that name; `data.describe` lists them.
    UnknownColumn,
    /// An axis is refused: it has no places, or they neither rise nor fall.
    Axis,
    /// A condition is refused: its name is empty or there twice, or its number is not finite.
    Condition,
    /// A limit is refused: its column holds no numbers, or its lower end is above its upper one.
    Limit,
    /// The box or the row range asked for has nothing in it.
    Empty,
    /// The grids being filled in the project would hold more than {max:?}: finish a grid you fill first, yours hold
    /// {own:?}; {most_by:?} holds the most.
    #[display(
        "The grids being filled in the project would hold more than {max:?}: finish a grid you fill first, yours hold {own:?}; {most_by:?} holds the most."
    )]
    GridsFull {
        /// The most that all of them hold.
        max: Bytes<u64>,
        /// What those of the caller hold.
        own: Bytes<u64>,
        /// Whose hold the most.
        most_by: ActorId,
    },
}

/// Why a file on this PC, or its bytes, are refused.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32, display)]
pub enum DiskError {
    /// No file at that path.
    NotFound,
    /// A file exists at that path; `replace` writes over it.
    Exists,
    /// The path lies outside the folders the caller may use.
    Refused,
    /// The file could not be read or written.
    Io,
    /// The drive would keep less than {keep:?} free, the setting data.keep_free.
    NoRoom {
        /// What stays free.
        keep: Bytes<u64>,
    },
    /// The parts of a file come in order: the next one begins at {next:?}.
    NotNext {
        /// Where it begins.
        next: Bytes<u64>,
    },
    /// The file holds no text; read its bytes.
    NoText,
    /// No text with a table in it can be read so; `data.preview_import` shows what the choices make of it.
    NoTable,
    /// No program of this PC opens such a file, or it is a program itself.
    NotOpened,
    /// Every part of a file says the same for `replace` as its first.
    OtherReplace,
    /// A file is as large as its first part said in `whole`; a later part says the same or nothing.
    OtherSize,
}

/// Why a setting of the project is refused.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32, display)]
pub enum SettingError {
    /// No setting has that key.
    UnknownKey,
    /// A project may not set that key: it is the person's, or this PC's.
    NotForProjects,
    /// The value is no TOML, or not one the key takes.
    WrongValue,
}

/// Why an importer takes no file in.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32, display)]
pub enum ImporterError {
    /// No importer of that id is there; `data.importers` lists them.
    NoSuchImporter,
    /// Its module waits until the person allows it in the Settings window.
    Waits,
    /// Its module has the network, so only the person at the window gives it a file: File > Import.
    WindowOnly,
    /// It does not work in a browser.
    NotHere,
    /// Its settings do not count: an unknown group or field, or a value one does not take. `data.steps.settings` lists them.
    Settings,
    /// It makes tracks, and only a file on this PC becomes one.
    NeedsFile,
    /// It does not take the file: of another kind, damaged, or too large for the session.
    Unread,
}

/// Why a command on data failed.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32, display)]
pub enum DataError {
    /// {lookup}
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// {why}
    Path {
        /// Why.
        why: PathError,
    },
    /// {why}
    Table {
        /// Why.
        why: TableError,
    },
    /// {why}
    Disk {
        /// Why.
        why: DiskError,
    },
    /// {why}
    Setting {
        /// Why.
        why: SettingError,
    },
    /// The entry is damaged, and only it; `data.describe` says how.
    Damaged,
    /// The entry changed since it was read; read it again.
    Conflict,
    /// The entry never had that version, or its bytes are gone.
    UnknownVersion,
    /// The track holds nothing such a table is made of.
    WrongTrack,
    /// No search of that number; it is forgotten a while after it ended.
    UnknownSearch,
    /// {why}
    Importer {
        /// Why.
        why: ImporterError,
    },
}
ww_api::api_error!(DataError);
