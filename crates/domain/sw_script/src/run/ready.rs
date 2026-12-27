//! Runs that stand ready before their time (SCR-13): the process is there and the text compiled, and all the script asks
//! of the app waits until the run is let go.

use super::{Kept, NewRun, Run, Runs, StartError};
use crate::control::Control;
use crate::lock::locked;
use core::fmt;
use std::sync::{Arc, Mutex};
use sw_script_api::ScriptRunId;

/// A run that stands ready. It counts among those that run, and nobody is told of it before [Self::go].
///
/// Dropped without that it ends: no command of it ran, so there is nothing to clean up.
#[must_use = "it ends when it is dropped"]
pub struct ReadyRun {
    run: Arc<Run>,
    kept: Arc<Mutex<Kept>>,
}

impl fmt::Debug for ReadyRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ReadyRun").field(&self.run.id).finish()
    }
}

impl ReadyRun {
    /// Lets it run; its time and its limits count from now on. `None` when it ended before: it was stopped, its place went
    /// to another one, or its project closes.
    #[must_use]
    pub fn go(self) -> Option<ScriptRunId> {
        if locked(&self.kept).closing.contains(&self.run.of.session) {
            return None;
        }
        let now = self.run.time.now();
        self.run.change(|shown| shown.started = now);
        self.run.control.go().then_some(self.run.id)
    }

    /// Whether it can still be let go.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.run.control.is_ready()
    }
}

impl Drop for ReadyRun {
    fn drop(&mut self) {
        if self.run.control.waits_for_go() {
            self.run.control.stop();
        }
    }
}

impl Runs {
    /// Starts `new` as [Self::start] does, and holds it until [ReadyRun::go].
    ///
    /// # Errors
    ///
    /// [StartError].
    pub fn make_ready(&self, new: NewRun) -> Result<ReadyRun, StartError> {
        let run = self.begin(new, Control::ready())?;
        Ok(ReadyRun { run, kept: self.0.clone() })
    }
}

impl Kept {
    /// How many runs have a place: those that go on and those that stand ready. One whose place was taken has none, though
    /// its process may take a moment to end.
    pub(super) fn running(&self) -> usize {
        let has_a_place = |run: &&Arc<Run>| {
            let is_out = run.control.waits_for_go() && !run.control.is_ready();
            !is_out && locked(&run.shown).ended.is_none()
        };
        self.runs.values().filter(has_a_place).count()
    }

    /// Ends the run made ready last, as its time comes latest. Whether there was one.
    pub(super) fn ends_a_ready_one(&self) -> bool {
        let last = self.runs.values().rev().find(|run| run.control.is_ready());
        if let Some(run) = last {
            run.control.stop();
        }
        last.is_some()
    }
}

/// Forgets `run`, which ended before it was let go, and wakes who waits for its end.
pub(super) fn never_went(run: &Run, others: &Mutex<Kept>) {
    // its thread may have broken while it still stood ready: nothing lets it go any more
    run.control.stop();
    locked(others).runs.remove(&run.id);
    let now = run.time.now();
    run.change(|shown| shown.ended = Some(now));
}
