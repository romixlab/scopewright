//! Which take of which card each run on the tapes is, read from the store once: a run keeps what it was begun with.

use std::collections::BTreeMap;
use std::sync::Mutex;
use sw_api_types::RunId;
use sw_capture::eventfull_store::Store;
use sw_session_host::lock::locked;
use sw_sound::TakeName;

/// Most runs whose names are held; past it they are read again.
const NAMES_MAX: usize = 4_096;

/// The takes known by their runs; `None` for a file's run.
#[derive(Default)]
pub(super) struct Names(Mutex<BTreeMap<RunId, Option<TakeName>>>);

impl Names {
    /// The take that `run` of `store` is; `None` for a file's, and for one that does not read, which is read again.
    pub(super) fn of(&self, store: &Store, run: RunId) -> Option<TakeName> {
        if let Some(known) = locked(&self.0).get(&run) {
            return known.clone();
        }
        // read outside the lock
        let record = store.run_record(run).ok()?;
        let name = sw_sound::source_of(&record).and_then(|source| TakeName::of(&source));
        let mut names = locked(&self.0);
        if names.len() >= NAMES_MAX {
            names.clear();
        }
        names.insert(run, name.clone());
        name
    }
}
