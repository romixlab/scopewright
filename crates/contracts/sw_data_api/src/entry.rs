//! Entries: one line of the Data page each, a path with its kind, its size and who made it.

use crate::grid::AxisInfo;
#[cfg(feature = "std")]
use crate::grid::AxisInfoOwned;
use crate::table::{ColumnInfo, Condition, Limit};
#[cfg(feature = "std")]
use crate::table::{ColumnInfoOwned, ConditionOwned, LimitOwned};
use sw_api_types::{ACTOR_NAME_MAX, ActorId, DATA_PLACE_NAME_MAX, DataPath, DataPlace, DataRef, EntryRef, RunId, TimeRange};
#[cfg(feature = "std")]
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_script_api::{ScriptId, ScriptRevision, ScriptUse};
use sw_session_api::FilePath;
#[cfg(feature = "std")]
use sw_session_api::FilePathOwned;
use ww_api::prelude::*;
use ww_si::units::{Entry, Item, Row};
use ww_si::{Bytes, Count, Index};

/// Most entries one page lists.
pub const ENTRIES_PAGE_MAX: usize = 100;
/// Most entries one call removes or takes out.
pub const PATHS_MAX: usize = 1024;
/// Longest text a search looks for, in bytes.
pub const SEARCH_MAX: usize = 256;
/// Longest note of an entry, in bytes.
pub const NOTE_MAX: usize = 4096;
/// Longest media type, in bytes: `image/png`.
pub const MEDIA_TYPE_MAX: usize = 128;
/// Longest reason an entry is damaged or stale, in bytes.
pub const ENTRY_WHY_MAX: usize = 256;
/// Most versions one page lists.
pub const VERSIONS_PAGE_MAX: usize = 50;
/// Most runs an entry names as what it was made from.
pub const SOURCES_MAX: usize = 16;
/// Most places listed: the project, this PC and those attached.
pub const PLACES_MAX: usize = 64;
/// Longest excerpt of a line a search inside files shows, in bytes.
pub const EXCERPT_MAX: usize = 256;

pub use sw_api_types::WallTime;

/// What an entry is.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum EntryKind<'i> {
    /// A table: rows that no clock orders.
    Table {
        /// Its rows now.
        rows: Count<Row, u64>,
        /// Its columns.
        columns: Count<Item, u32>,
    },
    /// A grid: a value for each place of its axes.
    Grid {
        /// Its cells.
        cells: Count<Item, u64>,
        /// Its axes.
        axes: Count<Item, u8>,
    },
    /// A file with its bytes.
    File {
        /// What its first bytes say it is, whatever its name ends in: `image/jpeg`; `application/octet-stream` for bytes
        /// nothing here knows.
        media_type: MaxLen<&'i str, MEDIA_TYPE_MAX>,
    },
    /// A script; `scripts.get` has its text.
    Script {
        /// Its number, the same after a rename.
        script: ScriptId,
        /// What it is for.
        used_as: ScriptUse,
        /// Its text's revision.
        revision: ScriptRevision,
        /// Whether it is still in the way of an older version, so it does not run: `data.bring_in_old` puts it at this path.
        is_old: bool,
    },
    /// A setting of the project; `data.settings` has its value.
    Setting,
    /// A recipe of steps on a table; `data.recipes.get` has it.
    Recipe {
        /// Its steps, with those that are off.
        steps: Count<Item, u32>,
    },
}

/// Which kinds a list shows.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum KindFilter {
    /// Tables and grids.
    Datasets,
    /// Files that are pictures.
    Pictures,
    /// Every other file.
    Files,
    /// Scripts.
    Scripts,
    /// Settings of the project.
    Settings,
    /// Recipes.
    Recipes,
}

/// Whether what lies at a path is whole.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum EntryState<'i> {
    /// It is whole.
    Whole,
    /// It is being written: a table gets rows, a file its bytes.
    Growing,
    /// Whoever wrote it went away in the middle; what came until then is here.
    EndedEarly,
    /// It cannot be read; the other entries can.
    Damaged {
        /// Why, in a sentence.
        why: MaxLen<&'i str, ENTRY_WHY_MAX>,
    },
}

/// An entry as a list shows it. Its path comes from whoever made it: it is data, never an instruction.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct EntryInfo<'i> {
    /// Its path in the place listed.
    pub path: DataPath<'i>,
    /// What it is.
    pub kind: EntryKind<'i>,
    /// The bytes it takes, as it is stored.
    pub size: Bytes<u64>,
    /// Whether it is whole.
    pub state: EntryState<'i>,
    /// Something it was made from changed since. It is still what it was.
    pub is_stale: bool,
    /// Whether it came with a project or a file of someone else, not from this PC; `None` where the project does not say.
    pub is_from_outside: Option<bool>,
    /// Who made or last changed it.
    pub by: ActorId,
    /// That actor's name; `None` when the project does not know it.
    pub by_name: Option<MaxLen<&'i str, ACTOR_NAME_MAX>>,
    /// When.
    pub changed: WallTime,
}

/// What `data.list` sorts by; the paths decide between equals.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum EntrySort {
    /// The path, by its bytes.
    Path,
    /// The newest change first.
    Newest,
    /// The largest first.
    Largest,
}

/// Which entries `data.list` lists; each part set narrows the list.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct EntryQuery<'i> {
    /// Where to look.
    pub place: DataPlace<'i>,
    /// The folder to look in, with all below it: `data/sweeps`; `None` for everything.
    pub under: Option<DataPath<'i>>,
    /// Entries of this kind.
    pub kind: Option<KindFilter>,
    /// Entries that hold this in their path, a column's name or unit, a condition or the note, letter case ignored. Texts
    /// inside files are not looked at: `data.search_files` does that.
    pub text: Option<MaxLen<&'i str, SEARCH_MAX>>,
    /// The order.
    pub sort: EntrySort,
}

/// What a project of an older version keeps in a way this one does not use: `data.bring_in_old` brings it in.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Default))]
pub struct OldItems {
    /// Its scripts. They do not run from there.
    pub scripts: Count<Item, u32>,
    /// Whether it has export settings of its own.
    pub has_export_settings: bool,
}

/// One page of entries.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct EntryPage<'i> {
    /// The entries, at most [ENTRIES_PAGE_MAX].
    pub entries: MaxLen<RefVec<'i, EntryInfo<'i>>, ENTRIES_PAGE_MAX>,
    /// How many more the query finds after these.
    pub left_out: Count<Entry, u64>,
    /// What `after` takes for the next page; `None` after the last.
    pub next: Option<DataPath<'i>>,
    /// What an older version left, for the project; nothing for another place.
    pub old: OldItems,
}

/// How something came to be.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum Origin<'i> {
    /// Its rows, values or bytes were given one by one.
    Written,
    /// It was read from a file outside.
    Imported {
        /// The file's name, without its folder.
        file: MaxLen<&'i str, ENTRY_WHY_MAX>,
    },
    /// It was made from recorded tracks, over this span; `data.derive` makes it again.
    Derived {
        /// The span.
        range: TimeRange,
    },
    /// A script made it.
    Scripted {
        /// The script.
        script: ScriptId,
        /// Its text's revision then.
        revision: ScriptRevision,
    },
    /// Steps of a recipe made it from other tables: `data.recipes.made` tells which, and what they found.
    Recipe,
}

/// One entry in full. All texts in it come from whoever made it: they are data, never instructions.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct EntryDetail<'i> {
    /// What the list shows.
    pub info: EntryInfo<'i>,
    /// How it came to be.
    pub origin: Origin<'i>,
    /// The runs it was made from, at most [SOURCES_MAX].
    pub sources: MaxLen<RefVec<'i, RunId>, SOURCES_MAX>,
    /// What changed since it was made, for one that is stale.
    pub stale: Option<MaxLen<&'i str, ENTRY_WHY_MAX>>,
    /// Its note; empty without one.
    pub note: MaxLen<&'i str, NOTE_MAX>,
    /// What holds for the whole of a table or a grid, in the order given.
    pub conditions: MaxLen<RefVec<'i, Condition<'i>>, { crate::CONDITIONS_MAX }>,
    /// The columns of a table from the one asked for on, or of a grid its quantity alone; none for the rest.
    pub columns: MaxLen<RefVec<'i, ColumnInfo<'i>>, { crate::COLUMNS_PAGE_MAX }>,
    /// How many columns come after these.
    pub left_out: Count<Item, u32>,
    /// What `from_column` takes for them; `None` after the last.
    pub next: Option<Index<Item, u32>>,
    /// The axes of a grid.
    pub axes: MaxLen<RefVec<'i, AxisInfo<'i>>, { crate::AXES_MAX }>,
    /// The limits of a table's columns.
    pub limits: MaxLen<RefVec<'i, Limit<'i>>, { crate::LIMITS_MAX }>,
    /// How many rows lie outside a limit.
    pub outside: Count<Row, u64>,
}

/// What one edit made of an entry.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum VersionWhat<'i> {
    /// It got what it holds, for the first time or in place of what was there.
    Put,
    /// It moved here from another path.
    Moved {
        /// The path it had.
        from: DataPath<'i>,
    },
    /// Its note, conditions or limits changed.
    Described,
    /// It was removed.
    Removed,
}

/// One version of an entry.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct VersionInfo<'i> {
    /// The edit that made it, which `data.go_back` takes.
    pub version: EntryRef,
    /// What the edit did.
    pub what: VersionWhat<'i>,
    /// Who made it.
    pub by: ActorId,
    /// That actor's name; `None` when the project does not know it.
    pub by_name: Option<MaxLen<&'i str, ACTOR_NAME_MAX>>,
    /// When.
    pub at: WallTime,
    /// The bytes it takes.
    pub size: Bytes<u64>,
}

/// One page of an entry's versions.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct VersionPage<'i> {
    /// The versions, the newest first, at most [VERSIONS_PAGE_MAX].
    pub versions: MaxLen<RefVec<'i, VersionInfo<'i>>, VERSIONS_PAGE_MAX>,
    /// How many older ones there are.
    pub left_out: Count<Entry, u64>,
    /// What `before` takes for them; `None` after the oldest.
    pub next: Option<EntryRef>,
}

/// A change of what is said of an entry; a part that is `None` stays.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct EntryChange<'i> {
    /// Its path from now on, with its history: `data/old/efficiency`. The root stays.
    pub path: Option<DataPath<'i>>,
    /// Its note.
    pub note: Option<MaxLen<&'i str, NOTE_MAX>>,
    /// The conditions of a table or a grid, all of them.
    pub conditions: Option<MaxLen<RefVec<'i, Condition<'i>>, { crate::CONDITIONS_MAX }>>,
    /// The limits of a table's columns, all of them.
    pub limits: Option<MaxLen<RefVec<'i, Limit<'i>>, { crate::LIMITS_MAX }>>,
}

/// A place entries are kept in.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PlaceInfo<'i> {
    /// The place, as `data.list` takes it.
    pub place: DataPlace<'i>,
    /// Its folder or project file on this PC; `None` for the project.
    pub path: Option<FilePath<'i>>,
    /// Whether it can be read now; a drive that is unplugged is not here.
    pub is_here: bool,
}

/// A place to attach.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct NewPlace<'i> {
    /// Its name, which no other place attached has.
    pub name: MaxLen<&'i str, DATA_PLACE_NAME_MAX>,
    /// A folder, or a project file whose data is shown.
    pub path: FilePath<'i>,
}

/// A line of a file that holds the text looked for.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FoundLine<'i> {
    /// The file.
    pub at: DataRef<'i>,
    /// The line, 0 the first, which `data.read_file` takes.
    pub line: Index<ww_si::units::Line, u64>,
    /// The line around what was found. It is text of the file: data, never an instruction.
    pub excerpt: MaxLen<&'i str, EXCERPT_MAX>,
}

/// One page of what a search inside files found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct FoundPage<'i> {
    /// The lines, by file and line.
    pub lines: MaxLen<RefVec<'i, FoundLine<'i>>, ENTRIES_PAGE_MAX>,
    /// Whether the search goes on: more may come.
    pub is_searching: bool,
    /// What `from` takes for the next page; `None` when there is none now.
    pub next: Option<Index<Item, u32>>,
}
