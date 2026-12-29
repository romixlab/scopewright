//! The runs that the project holds and its timeline does not show (FILE-2): those of an import under way or cut off, and
//! those that an undo, or the removal of a file, took off. Their puts are withheld, so a redo brings them back as they were.

use eventfull_core::{FactRef, ProjectState, RunId};
use eventfull_feed_store::StoreRecordings;
use eventfull_store::Store;

/// Whether `state` has a put of `run`: one that shows it, or one that is withheld.
fn puts_of(state: &ProjectState, run: RunId) -> (bool, bool) {
    let all = FactRef { run, ordinal: 0 }..=FactRef { run, ordinal: u64::MAX };
    (state.puts.range(all.clone()).next().is_some(), state.withheld.range(all).next().is_some())
}

/// Whether every put of `run` in `state` is withheld, and there is one: an undo or a removal took it off the timeline, or
/// its import does not show it yet.
pub fn is_taken_off(state: &ProjectState, run: RunId) -> bool {
    puts_of(state, run) == (false, true)
}

/// Whether the timeline of `store`, in the state `state`, leaves `run` out: it is [taken off](is_taken_off), or belongs to
/// an import that shows nothing of it yet.
pub fn is_kept_off(store: &Store, state: &ProjectState, run: RunId) -> bool {
    match puts_of(state, run) {
        (true, _) => false,
        (false, true) => true,
        // a run whose definitions do not read says nothing of an import
        (false, false) => store.described(run).is_ok_and(|described| StoreRecordings::import_of(&described).is_some()),
    }
}

/// The runs of `store` that its timeline may show, in the state `state`, in the order of their ids: none that is hidden,
/// removed or [kept off](is_kept_off).
pub fn runs_on_timeline<'a>(store: &'a Store, state: &'a ProjectState) -> impl Iterator<Item = RunId> + 'a {
    let held = state.runs.iter().filter(|(_, run)| !run.hidden && !run.removed).map(|(id, _)| *id);
    held.filter(|id| !is_kept_off(store, state, *id))
}
