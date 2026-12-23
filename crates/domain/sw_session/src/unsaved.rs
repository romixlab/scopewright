//! What no save has sealed yet: which project entries, and the runs a discard drops.

use crate::stored::{runs_of, tape_items};
use crate::{Run, Tape, TapeError, Tapes};
use std::collections::BTreeSet;
use sw_api_types::RunId;
use sw_api_types::eventfull_core::ProjectRef;

/// The project entries of actors that no save has sealed yet: the first of them and the last.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Unsaved {
    /// The first.
    pub(crate) first: ProjectRef,
    /// The last.
    pub(crate) last: ProjectRef,
}

impl Tapes {
    /// Drops every run no saved tape lists, such as a recording discarded: off its tape, off the timeline and hidden in
    /// the store. What it covered shows again, and no result over it shows; its bytes stay until the project is
    /// compacted. Call it once [Self::take_back] took back what moved runs between tapes.
    ///
    /// # Errors
    ///
    /// [TapeError::Capture] when the store does not hide a run; the runs before it are gone.
    pub fn drop_unsaved_runs(&mut self) -> Result<(), TapeError> {
        let state = self.captures().store().project().state();
        let saved: BTreeSet<RunId> = tape_items(&state).iter().flat_map(|(_, tape)| runs_of(tape)).map(|run| run.run).collect();
        let runs = self.list().iter().flat_map(Tape::runs).map(Run::id);
        let unsaved: Vec<RunId> = runs.filter(|run| !saved.contains(run)).collect();
        unsaved.into_iter().try_for_each(|run| self.drop_run(run))
    }
}
