//! What decoders left in a project, by the recording each output goes back to: an attachment that comes back with its project
//! takes its outputs over by it (DEC-12).
//!
//! The record of an output names the run of the recording that its decoder, or the first of the decoders before it, read. One
//! written before records did so names none, and stays as it is.

use crate::left::is_compared;
use crate::tracks::decoded_by;
use std::collections::BTreeMap;
use sw_capture::{Captures, RunId, runs_on_timeline};

/// The outputs on the timeline of `captures` whose tracks are told by `name`, by the run of the recording each was made of; of
/// two of one run the later on the timeline.
/// A run that does not read is left out.
#[must_use]
pub fn saved_outputs(captures: &Captures, name: &str) -> BTreeMap<RunId, RunId> {
    let store = captures.store();
    let state = store.project().state();
    let mut found = BTreeMap::new();
    for run in runs_on_timeline(store, &state) {
        if is_compared(&state, run) {
            continue;
        }
        let Ok(described) = store.described(run) else { continue };
        let is_own = described.tracks.values().filter_map(decoded_by).any(|(decoder, _)| decoder == name);
        if is_own && let Some(of) = recorded_as(captures, run) {
            found.insert(of, run);
        }
    }
    found
}

/// The run of the recording that `run` goes back to: the one its decoder read, or itself when no decoder wrote it. `None` for
/// an output that does not say, and for a run that does not read.
#[must_use]
pub fn recorded_as(captures: &Captures, run: RunId) -> Option<RunId> {
    let store = captures.store();
    if store.described(run).ok()?.tracks.values().all(|def| decoded_by(def).is_none()) {
        return Some(run);
    }
    store.run_record(run).ok()?.inputs.first().map(|input| input.run)
}
