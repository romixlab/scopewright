//! Runs deleted for good (FILE-24): the bytes each takes on the disk, and the project file written again without them.

use crate::{CaptureError, Captures};
use eventfull_core::RunId;
use eventfull_store::{RunNeeded, RunRefused, StoreError, describe};
use ww_si::Bytes;

/// Why runs were not deleted; nothing was then. Each reads as what a person is told.
#[derive(Debug)]
pub enum RemoveError {
    /// A reader holds this run: asked again once it lets go, it is deleted.
    Held(RunId),
    /// Someone writes this run.
    Written(RunId),
    /// The project still needs this run.
    Needed(RunId, RunNeeded),
    /// This run was never saved.
    Unsaved(RunId),
    /// This run does not read, so what needs it is not known.
    Unreadable(RunId),
    /// The project has no such run.
    Unknown(RunId),
    /// The project's state is not all that its file holds, or a deletion would lose what no read shows.
    State(CaptureError),
    /// The store refused, or could not write.
    Store(CaptureError),
}

impl core::fmt::Display for RemoveError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            RemoveError::Held(_) => "a file to delete is still read: try again in a moment",
            RemoveError::Written(_) => "a recording, a table or a script writes the project",
            RemoveError::Needed(_, why) => needed(why),
            RemoveError::Unsaved(_) => "a file to delete is not saved yet: save the project first",
            RemoveError::Unreadable(_) => "a file to delete cannot be read, so it stays",
            RemoveError::Unknown(_) => "the project does not hold a file to delete: look again",
            RemoveError::State(_) => "the project file is damaged: deleting could lose more",
            RemoveError::Store(_) => "the project file could not be written again",
        })
    }
}

/// `why` as a person is told it.
fn needed(why: &RunNeeded) -> &'static str {
    match why {
        RunNeeded::Shown => "the timeline shows a file to delete: look again",
        RunNeeded::Pinned { .. } => "a file to delete is pinned to a track",
        RunNeeded::NamedByPath { .. } => "a value in the project still names a file to delete",
        RunNeeded::NotClosed => "a file to delete was cut off: open the project again first",
        RunNeeded::OtherProject { .. } => "a file to delete lies in another project",
        RunNeeded::Removed => "a file to delete is gone already: look again",
        RunNeeded::HasBackfill { .. } | RunNeeded::BackfillOf { .. } => "a file to delete has late data in a run of its own",
    }
}

impl core::error::Error for RemoveError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            RemoveError::State(error) | RemoveError::Store(error) => Some(error),
            _ => None,
        }
    }
}

impl From<StoreError> for RemoveError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Runs(RunRefused::Held { run }) => Self::Held(run),
            StoreError::Runs(RunRefused::Writing { run }) => Self::Written(run),
            StoreError::Runs(RunRefused::Needed { run, why }) => Self::Needed(run, why),
            StoreError::Runs(RunRefused::Unsaved { run }) => Self::Unsaved(run),
            StoreError::Runs(RunRefused::Unreadable { run }) => Self::Unreadable(run),
            StoreError::Runs(RunRefused::NotFound { run }) => Self::Unknown(run),
            error @ StoreError::State(_) => Self::State(error.into()),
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
        let mut all = Bytes::new(0_u64);
        for track in described.tracks.values().map(describe::track_def_id) {
            all = Bytes::new(all.get().saturating_add(held.track_bytes(track)?.disk.unwrap_or(0)));
        }
        Ok(all)
    }

    /// The bytes that deleting `runs` would free at least; [Self::remove_runs] may free more. Nothing changes. It reads the
    /// index of the project, up to some hundred ms of it, so it is asked off the UI thread.
    ///
    /// # Errors
    ///
    /// [RemoveError], as [Self::remove_runs] would refuse; a project whose state is not whole is found only by that one.
    pub fn freed_min(&self, runs: &[RunId]) -> Result<Bytes<u64>, RemoveError> {
        Ok(Bytes::new(self.store().bytes_of_compact_runs(runs)?.bytes_freed_min()))
    }

    /// Deletes `runs` and no other, which nothing shows, for good, and gives back the bytes that freed on the disk: the
    /// project file is written again without them beside the old one and takes its place, so a crash leaves the one or the
    /// other.
    ///
    /// # Errors
    ///
    /// [RemoveError]; nothing is deleted then.
    pub fn remove_runs(&self, runs: &[RunId]) -> Result<Bytes<u64>, RemoveError> {
        Ok(Bytes::new(self.store().compact_runs(runs)?.bytes_freed()))
    }
}

#[cfg(test)]
mod tests {
    use super::{RemoveError, RunNeeded, RunRefused, StoreError};
    use crate::CaptureError;
    use eventfull_core::{ProjectId, RunId, TrackId};

    /// Longest reason that reaches a caller whole.
    const TOLD_MAX: usize = 64;

    #[test]
    fn each_refusal_is_told_in_words_that_fit() {
        let run = RunId { record: [1; 16], nonce: 2 };
        let needed = [
            RunNeeded::Shown,
            RunNeeded::Pinned { track: TrackId(1) },
            RunNeeded::NamedByPath { path: "data/a".to_owned() },
            RunNeeded::NotClosed,
            RunNeeded::OtherProject { project: ProjectId([3; 16]) },
            RunNeeded::Removed,
            RunNeeded::HasBackfill { backfill: run },
            RunNeeded::BackfillOf { of: run },
        ];
        let refused = needed.map(|why| RunRefused::Needed { run, why }).into_iter().chain([
            RunRefused::Held { run },
            RunRefused::Writing { run },
            RunRefused::Unsaved { run },
            RunRefused::Unreadable { run },
            RunRefused::NotFound { run },
        ]);
        for refused in refused {
            let error = RemoveError::from(StoreError::Runs(refused));
            assert!(!matches!(error, RemoveError::Store(_)), "it has words of its own: {error:?}");
            assert!(error.to_string().len() <= TOLD_MAX, "{error}");
        }
        let other = RemoveError::Store(CaptureError::from(StoreError::Runs(RunRefused::TooMany)));
        assert!(other.to_string().len() <= TOLD_MAX, "{other}");
    }
}
