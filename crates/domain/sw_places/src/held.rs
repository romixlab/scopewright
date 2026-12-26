//! What is remembered of the files of places: the project files opened last, and what each file is.

use crate::error::store;
use eventfull_core::{Actor, ActorId};
use eventfull_store::{Follow, ProjectOptions, Store, StoreOptions};
use std::collections::{BTreeMap, VecDeque};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sw_data::on_pc::wall_time;
use sw_data_api::{DataError, EntryInfoOwned, WallTime};
use sw_entries::Entries;
use sw_session_host::lock::locked;
use ww_si::{Bytes, Nanos};

/// Most project files that stay open.
const OPEN_MAX: usize = 8;
/// Most files of which it is remembered what they are.
const TOLD_MAX: usize = 50_000;

/// A file as it was at a moment: another length or another time means other bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub(crate) size: Bytes<u64>,
    pub(crate) changed: WallTime,
}

impl Stamp {
    pub(crate) fn of(said: &Metadata) -> Self {
        Self {
            size: Bytes::new(said.len()),
            changed: said.modified().map_or(WallTime::new(Nanos::new(0)), wall_time),
        }
    }
}

/// A project file that is open to read.
pub struct Opened {
    /// Its store.
    pub store: Arc<Store>,
    pub(crate) entries: Entries,
}

impl core::fmt::Debug for Opened {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Opened").field("store", &self.store).finish_non_exhaustive()
    }
}

impl Opened {
    /// Opens the project file at `path` to read, whoever writes it.
    pub(crate) fn new(path: &Path) -> Result<Self, DataError> {
        let opened = Store::open_read(path, options(), Follow::OnRefresh).map_err(|error| store(&error))?;
        Ok(Self { store: Arc::new(opened), entries: Entries::default() })
    }
}

/// How a project file of a place is opened: by nobody in particular.
pub(crate) fn options() -> StoreOptions {
    StoreOptions::new(ProjectOptions::new(Actor { id: ActorId(0), session: 0 }, "scopewright"))
}

/// See the module.
#[derive(Default)]
pub(crate) struct Held {
    open: Mutex<VecDeque<(PathBuf, Stamp, Arc<Opened>)>>,
    told: Mutex<BTreeMap<PathBuf, (Stamp, EntryInfoOwned)>>,
}

impl Held {
    /// The project file at `path`, as it is now.
    pub(crate) fn open(&self, path: &Path) -> Result<Arc<Opened>, DataError> {
        let now = Stamp::of(&path.metadata().map_err(|error| crate::error::io(&error))?);
        if let Some(opened) = self.opened(path, now) {
            return Ok(opened);
        }
        // opened without the lock: a large one takes its time, and others go on meanwhile
        let opened = Arc::new(Opened::new(path)?);
        let mut open = locked(&self.open);
        open.retain(|(at, _, _)| at != path);
        open.push_front((path.to_owned(), now, Arc::clone(&opened)));
        let kept = OPEN_MAX.min(open.len());
        let gone = open.split_off(kept);
        drop(open);
        // a store closes its file as it is dropped
        drop(gone);
        Ok(opened)
    }

    fn opened(&self, path: &Path, now: Stamp) -> Option<Arc<Opened>> {
        let mut open = locked(&self.open);
        let at = open.iter().position(|(at, stamp, _)| at == path && *stamp == now)?;
        let found = open.remove(at)?;
        let opened = Arc::clone(&found.2);
        open.push_front(found);
        Some(opened)
    }

    /// Lets go of the project file at `path`, which is about to be written.
    pub(crate) fn let_go(&self, path: &Path) {
        let mut open = locked(&self.open);
        let at = open.iter().position(|(at, _, _)| at == path);
        let gone = at.and_then(|at| open.remove(at));
        drop(open);
        drop(gone);
    }

    /// What `tell` said of the file at `path` when it was `now`, asked once.
    pub(crate) fn told(&self, path: &Path, now: Stamp, tell: impl FnOnce() -> EntryInfoOwned) -> EntryInfoOwned {
        if let Some((_, info)) = locked(&self.told).get(path).filter(|(stamp, _)| *stamp == now) {
            return info.clone();
        }
        let info = tell();
        let mut told = locked(&self.told);
        if told.len() >= TOLD_MAX {
            told.clear();
        }
        told.insert(path.to_owned(), (now, info.clone()));
        info
    }
}
