//! The tables of many files on their way into a project, listed together (DATA-15).

use crate::host::ImportHost;
use crate::job::{Outcome, is_open};
use crate::picked::TakeIn;
use crate::several::Shared;
use eventfull_dataset::{Columns, Values};
use eventfull_reader_api::RestOwned;
use eventfull_store::Store;
use eventfull_store::project::ENTRY_BYTES_MAX;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::import::{ImportError, Imported, Report, SinkError, TableSink};
use sw_data::tables::StoreSink;
use ww_si::units::Item;
use ww_si::{Bytes, Index};

/// The most that one step of undo lists. The store holds an entry of twice that, so what is only estimated has room.
const LISTING_MAX: Bytes<u64> = Bytes::new((ENTRY_BYTES_MAX / 2) as u64);

/// A table that is whole after its file was read, and listed with those of the other files.
pub(crate) struct Later(pub(crate) StoreSink);

impl TableSink for Later {
    type Kept = StoreSink;

    fn begin(&mut self, columns: &Columns) -> Result<(), SinkError> {
        self.0.begin(columns)
    }

    fn room(&mut self) -> Result<Option<Bytes<u64>>, SinkError> {
        self.0.room()
    }

    fn append(&mut self, cells: Vec<Values>) -> Result<(), SinkError> {
        self.0.append(cells)
    }

    fn rest(&mut self, rest: &RestOwned) -> Result<(), SinkError> {
        self.0.rest(rest)
    }

    fn whole(&mut self, report: &Report) -> Result<(), SinkError> {
        self.0.whole(report)
    }

    fn list(_tables: &mut [Self]) -> Result<(), SinkError> {
        Ok(())
    }

    fn kept(self) -> StoreSink {
        self.0
    }
}

/// Tells the window what each file came to: the paths of its tables, or why it has none.
type Tells = Shared<Result<Vec<String>, String>>;

/// A file that was read whole.
pub(crate) struct Read {
    paths: Vec<String>,
    is_replacing: bool,
    tables: Vec<StoreSink>,
}

/// The files of one import that were read so far.
pub(crate) struct Batch<'a> {
    host: &'a Arc<dyn ImportHost>,
    store: &'a Arc<Store>,
    person: ActorId,
    tells: &'a Tells,
    whole: Vec<(Index<Item, u32>, Read)>,
    /// The paths of all their tables.
    paths: BTreeSet<String>,
    /// Why the first file that failed did.
    failed: Option<ImportError>,
}

impl Read {
    /// The file that `new` asked for, with its tables as they were read.
    pub(crate) fn new(paths: Vec<String>, is_replacing: bool, tables: Vec<Imported<StoreSink>>) -> Self {
        Self {
            paths,
            is_replacing,
            tables: tables.into_iter().map(|table| table.kept).collect(),
        }
    }

    /// The first of its paths that something of `store` took meanwhile.
    fn taken(&self, store: &Store) -> Option<&String> {
        self.paths.iter().find(|path| !self.is_replacing && store.path_value(path).is_some())
    }

    /// What listing it writes.
    fn listing(&self) -> Bytes<u64> {
        self.tables.iter().map(StoreSink::listing).fold(Bytes::new(0), Bytes::saturating_add)
    }
}

/// `files` in as few steps as the store holds. The tables of one file are never in two.
fn steps(files: Vec<(Index<Item, u32>, Read)>) -> Vec<Vec<(Index<Item, u32>, Read)>> {
    let mut steps: Vec<Vec<(Index<Item, u32>, Read)>> = Vec::new();
    let mut room = Bytes::new(0);
    for file in files {
        let takes = file.1.listing();
        if takes <= room
            && let Some(step) = steps.last_mut()
        {
            step.push(file);
            room = room.saturating_sub(takes);
        } else {
            steps.push(vec![file]);
            room = LISTING_MAX.saturating_sub(takes);
        }
    }
    steps
}

impl<'a> Batch<'a> {
    pub(crate) fn new((host, store): (&'a Arc<dyn ImportHost>, &'a Arc<Store>), person: ActorId, tells: &'a Tells) -> Self {
        Self {
            host,
            store,
            person,
            tells,
            whole: Vec::new(),
            paths: BTreeSet::new(),
            failed: None,
        }
    }

    /// The paths `new` asks for, where no file before it has one of them.
    pub(crate) fn free(&self, new: &TakeIn) -> Result<Vec<String>, ImportError> {
        let paths: Vec<String> = new.parts.iter().map(|part| part.path.clone()).collect();
        match paths.iter().find(|path| self.paths.contains(*path)) {
            None => Ok(paths),
            Some(path) => {
                let why = format!("another file of this import has the path {path}");
                Err(ImportError::Sink(SinkError::Failed(why.into())))
            }
        }
    }

    /// The file `at` was read, or failed.
    pub(crate) fn came(&mut self, at: Index<Item, u32>, came: Result<Read, ImportError>) {
        match came {
            Ok(read) => {
                self.paths.extend(read.paths.iter().cloned());
                self.whole.push((at, read));
            }
            Err(error) => self.fails(at, error),
        }
    }

    fn fails(&mut self, at: Index<Item, u32>, error: ImportError) {
        self.tells.came(at, Err(error.to_string()));
        self.failed.get_or_insert(error);
    }

    /// Lists the tables of every file that was read, also where the person stopped the rest; nothing for one who was stopped
    /// or left, or for a project that is closed. The paths, or why there is none.
    pub(crate) fn list(mut self, is_stopped: bool) -> Outcome {
        if !self.host.goes_on(self.person) || !is_open(&**self.host, self.store) {
            return Err(ImportError::Cancelled);
        }
        let mut free = Vec::new();
        for (at, read) in core::mem::take(&mut self.whole) {
            // else one path taken meanwhile would keep every file out
            match read.taken(self.store).map(|path| format!("its path {path} was taken meanwhile")) {
                Some(why) => self.fails(at, ImportError::Sink(SinkError::Failed(why.into()))),
                None => free.push((at, read)),
            }
        }
        let mut listed = Vec::new();
        for step in steps(free) {
            listed.extend(self.list_step(step));
        }
        match self.failed {
            _ if !listed.is_empty() => Ok(listed),
            Some(error) if !is_stopped => Err(error),
            _ => Err(ImportError::Cancelled),
        }
    }

    /// Lists the tables of `step` as one step of undo, all or none; the paths listed.
    fn list_step(&mut self, step: Vec<(Index<Item, u32>, Read)>) -> Vec<String> {
        let (mut tables, mut files, mut listed) = (Vec::new(), Vec::new(), Vec::new());
        for (at, read) in step {
            tables.extend(read.tables);
            files.push((at, read.paths));
        }
        match StoreSink::list(&mut tables) {
            Ok(()) => {
                self.tells.stepped();
                for (at, paths) in files {
                    listed.extend(paths.iter().cloned());
                    self.tells.came(at, Ok(paths));
                }
            }
            Err(error) => {
                for (at, _) in files {
                    self.tells.came(at, Err(error.to_string()));
                }
                self.failed.get_or_insert(ImportError::Sink(error));
            }
        }
        listed
    }
}
