//! What becomes of the results when the session leaves their store: a project saved elsewhere, closed or opened (TL-278).

use super::{Kind, Results, drop_run};
use crate::work::{Host, locked};
use sw_capture::Captures;

impl<S> Results<S> {
    /// Forgets the entries, of a store the session left, and asks the jobs that still write one to stop.
    pub(super) fn forget(&mut self) {
        self.store = None;
        let entries = self.entries.drain(..);
        for entry in entries.flat_map(|mut entry| core::mem::take(&mut entry.before).into_iter().chain([entry])) {
            if let Some(stop) = entry.running {
                stop.ask();
                self.left.push(entry.output.run);
            }
        }
    }
}

/// Forgets the results of `kind` in `captures`, a store `session` left: the jobs that still write one are asked to stop,
/// and a saved run of theirs is dropped, as the project would show the part it holds as a whole result.
pub(crate) fn leave<H: Host, S>(kind: &Kind<S>, session: &H, captures: &Captures) {
    let left = {
        let mut list = locked((kind.results)(session.work()));
        if list.store != Some(session.store()) {
            list.forget();
        }
        core::mem::take(&mut list.left)
    };
    for run in left.into_iter().filter(|run| !captures.store().is_unsaved(*run)) {
        drop_run(session, captures, run);
    }
}
