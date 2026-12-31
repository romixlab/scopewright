//! The runs an attachment decodes: those it finds its inputs on, and which of them changed since.

use super::{COMMAND, Decoded, Following, SessionHost, Turn, drop_output};
use crate::logged;
use sw_api_types::RunId;
use sw_capture::Captures;
use sw_decode::{find_inputs, items_held, ports_for};
use sw_jobs::Busy;

/// The store of `session` and the runs of its tapes, by their starts.
pub(crate) fn runs(session: &dyn SessionHost) -> (Captures, Vec<RunId>) {
    let tapes = session.tapes();
    let mut runs: Vec<_> = tapes.list().iter().flat_map(|tape| tape.runs()).map(|run| (run.start(), run.id())).collect();
    runs.sort_by_key(|(start, _)| start.raw());
    (tapes.captures().clone(), runs.into_iter().map(|(_, run)| run).collect())
}

impl Following {
    /// The first run not decoded yet, its job started; `None` when there is none.
    ///
    /// # Errors
    ///
    /// [Busy] when every job of the session runs.
    pub(crate) fn next_turn(&self, session: &dyn SessionHost) -> Result<Option<Turn>, Busy> {
        let (captures, runs) = runs(session);
        let known = |run: &RunId| self.decoded.iter().any(|decoded| decoded.input == *run);
        for run in runs.into_iter().filter(|run| !known(run)) {
            let ports = ports_for(&self.plan.recipe.kind.about, self.plan.sources.len());
            let inputs = (&*ports, self.plan.sources.as_slice());
            // a run that does not read, or holds other items under that name, is not one to decode
            let Ok(Some(tracks)) = find_inputs(&captures, run, inputs) else {
                continue;
            };
            let (job, stop) = session.work().jobs().start(COMMAND, self.plan.actor, &self.phase("reading"))?;
            return Ok(Some(Turn { captures, run, tracks, job, stop }));
        }
        Ok(None)
    }

    /// Forgets the runs decoded that got more since, or are on no tape any more, and drops what was made of them.
    pub(super) fn forget_changed(&mut self, session: &dyn SessionHost) {
        let (captures, runs) = runs(session);
        let stores = session.store();
        let moved = core::mem::replace(&mut self.stores, stores) != stores;
        for old in self.decoded.extract_if(.., |old| moved || !runs.contains(&old.input) || has_more(&captures, old)) {
            // in another store the run may never have come along
            if let Err(error) = drop_output(&captures, &old)
                && !moved
            {
                logged::project_failed("cleared of a decoded track", &error);
            }
        }
        if moved {
            self.drop_stale(&captures, |_| true);
        }
    }
}

/// Whether the run of `old`, still written, holds more than was read of it.
fn has_more(captures: &Captures, old: &Decoded) -> bool {
    let held = items_held(captures, old.input, &old.tracks);
    old.read.is_some_and(|read| matches!(held, Ok(Some(held)) if held > read))
}
