//! The files taken off the timeline whose bytes the project still holds (FILE-24): which runs they are, and their deletion.
//!
//! Two sorts are files for sure. An undo or a removal keeps a run off the timeline ([crate::off]), and an entry may show it
//! again. A run dropped for good is hidden in the store: an import cut off, a file on a tape removed, a file removed before
//! 0.37. Of the hidden runs only those that a file reader wrote count. The tracks and clips an undo took back, the results
//! of analyses and whatever else the store hides are left alone.

use crate::import::IMPORT;
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use eventfull_feed_store::StoreRecordings;
use std::sync::PoisonError;
use sw_api_types::RunId;
use sw_api_types::eventfull_core::ProjectState;
use sw_capture::is_taken_off;
use sw_items::ITEMS_CRATE;
use sw_items::sound::SOUND_SOURCE_PATH;

/// A file whose bytes the project holds and its timeline does not show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffFile {
    /// Its run.
    pub run: RunId,
    /// The file's name, where the project still knows it.
    pub file: Option<String>,
    /// Whether an undo or a redo may still show it: false for one dropped for good.
    pub comes_back: bool,
}

impl Tapes {
    /// The files taken off the timeline that may be deleted for good, those that an undo or a redo may show first.
    pub fn off_files(&self) -> Vec<OffFile> {
        let store = self.captures().store();
        let state = store.project().state();
        let of_paths = store.runs_of_paths();
        let goes = |run: &RunId| !of_paths.contains(run) && !store.is_unsaved(*run);
        let kept = self
            .off
            .iter()
            .flat_map(|tape| &tape.runs)
            .filter(|run| goes(&run.id()) && is_taken_off(&state, run.id()));
        let kept = kept.map(|run| OffFile {
            run: run.id(),
            file: run.file().map(str::to_owned),
            comes_back: true,
        });
        let dropped = self.dropped(&state).into_iter().filter(goes);
        kept.chain(dropped.map(|run| OffFile { run, file: None, comes_back: false })).collect()
    }

    /// The hidden runs of `state` whose bytes are there and that a file reader wrote.
    fn dropped(&self, state: &ProjectState) -> Vec<RunId> {
        let hidden = state.runs.iter().filter(|(_, run)| run.hidden && !run.removed).map(|(id, _)| *id);
        hidden.filter(|run| !self.may_redo(*run) && self.is_of_file(*run)).collect()
    }

    /// Whether a redo of this session brings the hidden `run` back: a track made, or a clip.
    fn may_redo(&self, run: RunId) -> bool {
        self.aside.iter().any(|held| held.id() == run) || self.clips.contains_key(&run)
    }

    /// Whether `run` was written from a file: an import marked it, or its record says what the sound file said of itself.
    /// One that does not read is left alone.
    fn is_of_file(&self, run: RunId) -> bool {
        let store = self.captures().store();
        let marked = store
            .described(run)
            .is_ok_and(|said| StoreRecordings::import_of(&said).is_some_and(|name| name.starts_with(IMPORT)));
        marked
            || store.run_record(run).is_ok_and(|record| {
                let source = record.application.map(|item| item.ty);
                source.is_some_and(|ty| ty.krate.crate_id == ITEMS_CRATE && ty.path == SOUND_SOURCE_PATH)
            })
    }

    /// Whether a file is being read into the project.
    pub fn imports(&self) -> bool {
        !self.running.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    }

    /// Lets go of `runs`, which were deleted for good: no tape lists them any more, and the item of a tape that held nothing
    /// else goes. The session lets go of them also where the project cannot be written.
    ///
    /// # Errors
    ///
    /// [TapeError::Capture] or [TapeError::Encode] when an item cannot be put. A project opened again leaves out a run
    /// that is gone, so the items may be put later.
    pub fn forget_off(&mut self, runs: &[RunId]) -> Result<(), TapeError> {
        let mut emptied = Vec::new();
        for off in &mut self.off {
            let held = off.runs.len();
            off.runs.retain(|run| !runs.contains(&run.id()));
            if off.runs.len() == held {
                continue;
            }
            off.stored = false;
            if let Some(shown) = self.tapes.iter_mut().find(|tape| tape.id() == off.id()) {
                shown.stored = false;
            } else if off.runs.is_empty() {
                emptied.extend(off.item());
            }
        }
        self.off.retain(|tape| !tape.runs.is_empty());
        for item in emptied {
            crate::item::delete(&self.captures, item).map_err(TapeError::Capture)?;
        }
        self.put_tapes()
    }
}
