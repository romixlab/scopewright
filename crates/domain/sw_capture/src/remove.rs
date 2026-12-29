//! Runs deleted for good (FILE-24): the bytes each takes on the disk, and the project file written again without them.

use crate::{CaptureError, Captures};
use eventfull_core::RunId;
use eventfull_store::{RunRefused, StoreError, describe};
use ww_si::Bytes;

/// Why runs were not deleted; nothing was then.
#[derive(Debug)]
pub enum RemoveError {
    /// The store would delete this run too, which it hides and nobody asked about.
    Other(RunId),
    /// A reader holds this run: asked again once it lets go, it is deleted.
    Held(RunId),
    /// Someone writes this run.
    Written(RunId),
    /// The store refused, or could not write.
    Store(CaptureError),
}

impl core::fmt::Display for RemoveError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            RemoveError::Other(_) => "a track that was undone would go too",
            RemoveError::Held(_) => "a file to delete is still read",
            RemoveError::Written(_) => "the project is written",
            RemoveError::Store(_) => "the project file could not be written again",
        })
    }
}

impl core::error::Error for RemoveError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            RemoveError::Store(error) => Some(error),
            RemoveError::Other(_) | RemoveError::Held(_) | RemoveError::Written(_) => None,
        }
    }
}

impl From<StoreError> for RemoveError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Runs(RunRefused::Held { run }) => Self::Held(run),
            StoreError::Runs(RunRefused::Writing { run }) => Self::Written(run),
            error => Self::Store(error.into()),
        }
    }
}

impl Captures {
    /// The bytes the tracks of `run` take on the disk; 0 for a run kept in memory.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the run cannot be read.
    pub fn run_bytes(&self, run: RunId) -> Result<Bytes<u64>, CaptureError> {
        let held = self.store().read_run(run)?;
        let described = self.store().described(run)?;
        let mut bytes = 0_u64;
        for track in described.tracks.values().map(describe::track_def_id) {
            bytes = bytes.saturating_add(held.track_bytes(track)?.disk.unwrap_or(0));
        }
        Ok(Bytes::new(bytes))
    }

    /// Deletes `runs`, which nothing shows, for good, and gives back the bytes they took on the disk: the project file is
    /// written again without them beside the old one and takes its place, so a crash leaves the one or the other. The
    /// project must not be written meanwhile.
    ///
    /// # Errors
    ///
    /// [RemoveError]; nothing is deleted then.
    pub fn remove_runs(&self, runs: &[RunId]) -> Result<Bytes<u64>, RemoveError> {
        let store = self.store();
        let state = store.project().state();
        let of_paths = store.runs_of_paths();
        let hidden = state.runs.iter().filter(|(_, run)| run.hidden && !run.removed).map(|(id, _)| id);
        if let Some(other) = hidden.filter(|id| !runs.contains(id)).find(|id| !of_paths.contains(id)) {
            return Err(RemoveError::Other(*other));
        }
        for run in runs {
            if state.runs.get(run).is_some_and(|held| !held.hidden) {
                store.delete_run(*run)?;
            }
        }
        Ok(Bytes::new(store.compact()?.bytes_freed()))
    }
}
