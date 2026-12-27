//! A project with tables, filled as the commands fill them.

use eventfull_core::{Actor, ActorId as StoreActor, ClockKey, InputReadOwned, ProducerOwned, RunId, RunRecordOwned};
use eventfull_dataset::OpenDataset;
use eventfull_store::{Store, StoreOptions};
use std::sync::Arc;
use sw_api_types::{ActorId, DataPathOwned, DataPlaceOwned};
use sw_data::files::FileWriter;
use sw_data::tables::{Maker, Tables, WriterId, open};
use sw_data_api::{
    CellKindOwned, ColumnNameOwned, ColumnRoleOwned, ConditionOwned, ConditionSaysOwned, DataCellOwned, DataError, EntryInfoOwned,
    EntryPageOwned, EntryQueryOwned, EntrySort, NewCellsOwned, NewColumnOwned, NewDatasetOwned, NewRowOwned, NewShapeOwned,
};
use sw_entries::Entries;
use ww_api::prelude::MaxLen;
use ww_version::{FullVersionOwned, VersionOwned};

pub(crate) const ANNE: WriterId = WriterId { actor: ActorId(1), connection: 1 };

/// A project, who fills its tables and what is known of its entries.
pub(crate) struct Project {
    pub(crate) store: Arc<Store>,
    pub(crate) tables: Tables,
    pub(crate) entries: Entries,
    _root: tempfile::TempDir,
}

pub(crate) fn len<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short enough")
}

pub(crate) fn path(path: &str) -> DataPathOwned {
    DataPathOwned(len(path))
}

fn few<T, const MAX: usize>(list: Vec<T>) -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(list).expect("few")
}

/// Who writes; the runs `from` are what it was made from.
fn maker(from: &[RunId]) -> Maker {
    let read = |run: &RunId| InputReadOwned { run: *run, tracks: Vec::new(), last_close: None };
    Maker {
        by: Actor { id: StoreActor(0), session: 0 },
        record: RunRecordOwned {
            producer: ProducerOwned {
                id: "test".into(),
                version: FullVersionOwned::new("sw_entries".into(), VersionOwned::new(0, 1, 0)),
                git_sha: String::new(),
            },
            settings: None,
            inputs: from.iter().map(read).collect(),
            covers: None,
            covers_parts: Vec::new(),
            application: None,
            aliases: Vec::new(),
        },
    }
}

/// A table with one column of gains in dB, measured at `board`, with `note`.
fn gain(at: &str, board: &str, note: &str) -> NewDatasetOwned {
    let column = NewColumnOwned {
        name: ColumnNameOwned(len("gain")),
        unit: len("dB"),
        kind: CellKindOwned::Number,
        role: ColumnRoleOwned::Measured,
    };
    let board = ConditionOwned { name: len("board"), says: ConditionSaysOwned::Text(len(board)) };
    NewDatasetOwned {
        path: path(at),
        shape: NewShapeOwned::Table { columns: few(vec![column]) },
        conditions: few(vec![board]),
        note: len(note),
        replace: true,
    }
}

impl Project {
    pub(crate) fn new() -> Self {
        let root = tempfile::tempdir().expect("scratch");
        let store = Store::open(&root.path().join("p.wwt"), StoreOptions::deterministic()).expect("a project");
        let store = Arc::new(store);
        Self {
            tables: Tables::new(&store, ClockKey(0x5e)),
            store,
            entries: Entries::default(),
            _root: root,
        }
    }

    /// Begins a table at `at` with `rows` rows.
    pub(crate) fn begin(&self, at: &str, rows: usize) {
        self.begin_from(at, rows, &[]);
    }

    fn begin_from(&self, at: &str, rows: usize, from: &[RunId]) {
        self.tables.create(ANNE, maker(from), &gain(at, "", ""), None).expect("made");
        self.add(at, rows);
    }

    pub(crate) fn add(&self, at: &str, rows: usize) {
        let row = |n| NewRowOwned { cells: few(vec![DataCellOwned::Number(n as f64)]) };
        if rows > 0 {
            let rows = NewCellsOwned::Rows(few((0..rows).map(row).collect()));
            self.tables.append(ANNE, at, None, &rows).expect("added");
        }
    }

    /// A whole table at `at` with `rows` rows, made from the runs `from`.
    pub(crate) fn whole_from(&self, at: &str, rows: usize, from: &[RunId]) {
        self.begin_from(at, rows, from);
        self.tables.finish(ANNE, at).expect("whole");
    }

    pub(crate) fn whole(&self, at: &str, rows: usize) {
        self.whole_from(at, rows, &[]);
    }

    /// A whole table without rows at `at`, measured at `board`, with `note`.
    pub(crate) fn told(&self, at: &str, board: &str, note: &str) {
        self.tables.create(ANNE, maker(&[]), &gain(at, board, note), None).expect("made");
        self.tables.finish(ANNE, at).expect("whole");
    }

    /// Keeps the file `bytes` at `at`.
    pub(crate) fn keep(&self, at: &str, bytes: &[u8]) {
        let mut file = FileWriter::begin(&self.store, at, false).expect("begun");
        file.write(bytes).expect("written");
        file.finish(maker(&[]).by, None).expect("kept");
    }

    /// Sets `key` of the project to `value`.
    pub(crate) fn set(&self, key: &str, value: &str) {
        sw_data::settings::put(&self.store, maker(&[]).by, (key, None), value).expect("set");
    }

    /// The run with the rows of the table at `at`.
    pub(crate) fn run(&self, at: &str) -> RunId {
        match open(&self.store, at).expect("it opens") {
            OpenDataset::Table(_) => self.store.path_value(at).expect("there").runs[0],
            OpenDataset::Grid(_) => panic!("a table"),
        }
    }

    pub(crate) fn page(&self, query: &EntryQueryOwned, after: Option<&str>) -> Result<EntryPageOwned, DataError> {
        self.entries.page(&self.store, query, after.map(path).as_ref(), Vec::new())
    }

    /// The entry at `at`.
    pub(crate) fn entry(&self, at: &str) -> EntryInfoOwned {
        let page = self.page(&all(), None).expect("a page");
        page.entries.iter().find(|entry| entry.path.0.as_str() == at).expect("listed").clone()
    }

    /// The paths that `query` finds, in its order.
    pub(crate) fn found(&self, query: &EntryQueryOwned) -> Vec<String> {
        paths(&self.page(query, None).expect("a page"))
    }
}

pub(crate) fn paths(page: &EntryPageOwned) -> Vec<String> {
    page.entries.iter().map(|entry| entry.path.0.to_string()).collect()
}

/// Asks for every entry of the project by path.
pub(crate) fn all() -> EntryQueryOwned {
    EntryQueryOwned {
        place: DataPlaceOwned::Project,
        under: None,
        kind: None,
        text: None,
        sort: EntrySort::Path,
    }
}
