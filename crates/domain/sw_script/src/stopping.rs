//! The end of the runs of a project that closes, and what stays on after them.

use crate::end::LeftOn;
use crate::lock::locked;
use crate::run::{Kept, Run, RunOf, Runs};
use crate::value::Value;
use core::future::poll_fn;
use core::task::Poll;
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, SessionId, SessionTime};
use sw_script_api::{LeftOnOwned, ScriptRunOn};
use wire_weaver::call::BoxFuture;
use ww_si::Nanos;

/// Longest the end of a run is waited for, in nanoseconds: its `on_end`, its safe values and the
/// values put back take 5 s each, the grace of its process 2 s. One that takes longer is a bug, and holds nobody.
const ENDS_MAX: i64 = 20_000_000_000;

/// While one is held, no run starts in its session.
pub struct Closing {
    kept: Arc<Mutex<Kept>>,
    session: SessionId,
}

impl Drop for Closing {
    fn drop(&mut self) {
        let mut kept = locked(&self.kept);
        if let Some(at) = kept.closing.iter().position(|session| *session == self.session) {
            kept.closing.swap_remove(at);
        }
    }
}

impl Runs {
    /// Lets no run start in `session` until the answer drops.
    #[must_use]
    pub fn closing(&self, session: SessionId) -> Closing {
        locked(&self.0).closing.push(session);
        Closing { kept: self.0.clone(), session }
    }

    /// The runs that `is_meant` picks and that did not end, the oldest first.
    fn alive(&self, is_meant: impl Fn(&RunOf) -> bool) -> Vec<Arc<Run>> {
        let runs: Vec<_> = locked(&self.0).runs.values().filter(|run| is_meant(&run.of)).cloned().collect();
        runs.into_iter().filter(|run| locked(&run.shown).ended.is_none()).collect()
    }

    /// The runs that go on in `session`, of every session for `None`, the oldest first.
    #[must_use]
    pub fn running(&self, session: Option<SessionId>) -> Vec<RunOf> {
        self.alive(|of| session.is_none_or(|session| of.session == session))
            .iter()
            // one that stands ready for its time did nothing yet
            .filter(|run| !run.control.waits_for_go())
            .map(|run| run.of)
            .collect()
    }

    /// Stops the runs that `is_meant` picks, as [Self::stop] does, and is ready once each ended: its `on_end` ran and its
    /// values are back, each within its limit. False when one did not end in time.
    pub async fn end(&self, is_meant: impl Fn(&RunOf) -> bool) -> bool {
        let mut late: Option<BoxFuture<'static, ()>> = None;
        poll_fn(|cx| {
            let alive = self.alive(&is_meant);
            let Some(first) = alive.first() else { return Poll::Ready(true) };
            for run in &alive {
                run.control.stop();
            }
            // one that ended since it was listed wakes nobody, so it does not count
            if !alive.iter().fold(false, |waits, run| run.wakes_at_end(cx.waker()) || waits) {
                return Poll::Ready(true);
            }
            let late = late.get_or_insert_with(|| {
                let until = first.time.now().raw().saturating_add(ENDS_MAX);
                first.time.sleep_until(SessionTime::new(Nanos::new(until)))
            });
            late.as_mut().poll(cx).map(|()| false)
        })
        .await
    }

    /// Stops the runs of `session`, whose project closed, and forgets those that ended.
    pub fn forget(&self, session: SessionId) {
        self.stop_all(session);
        locked(&self.0)
            .runs
            .retain(|_, run| run.of.session != session || locked(&run.shown).ended.is_none());
    }

    /// What the ended runs of `session`, of every session for `None`, left on, the newest run first, each path once.
    #[must_use]
    pub fn left_on(&self, session: Option<SessionId>) -> Vec<(RunOf, LeftOnOwned)> {
        let mut all: Vec<(RunOf, LeftOnOwned)> = Vec::new();
        for run in ended(&self.0, |of| session.is_none_or(|session| of.session == session)).iter().rev() {
            for left in locked(&run.shown).left_on.list().into_inner() {
                if !all.iter().any(|(of, known)| of.session == run.of.session && known.path == left.path) {
                    all.push((run.of, left));
                }
            }
        }
        all
    }

    /// Takes `path` off what the ended runs of `session` left on. Whether it was there.
    #[must_use]
    pub fn leave_on(&self, session: SessionId, path: &str) -> bool {
        self.no_longer(|of| of.session == session, |left_on| left_on.forget(path))
    }

    /// The command `path` was done by `by`, in whichever session, as all share the devices: what it switches off is no
    /// longer left on. Whether something was.
    #[must_use]
    pub fn called(&self, by: ActorId, path: &str) -> bool {
        for run in self.others(by) {
            locked(&run.shown).left_on.called(path);
        }
        self.no_longer(|_| true, |left_on| left_on.called(path))
    }

    /// The property `path` was given `value` by `by`, in whichever session: one off, or back at its value from before a
    /// run, is no longer left on, and a run that goes on does not put it back. Whether something was left on.
    #[must_use]
    pub fn written(&self, by: ActorId, path: &str, value: &Value) -> bool {
        for run in self.others(by) {
            let is_taken = {
                let mut shown = locked(&run.shown);
                let was_safe = shown.safe.taken_over(path);
                shown.left_on.taken_over(path) || was_safe
            };
            if is_taken {
                run.print(&format!("`{path}` was set by someone else: the end of the script leaves it so"));
            }
        }
        self.no_longer(|_| true, |left_on| left_on.written(path, value))
    }

    /// The runs on real devices that go on and act as another than `by`.
    fn others(&self, by: ActorId) -> Vec<Arc<Run>> {
        self.alive(|of| is_real(of) && of.actor != by)
    }

    fn no_longer(&self, is_meant: impl Fn(&RunOf) -> bool, mut take: impl FnMut(&mut LeftOn) -> bool) -> bool {
        let runs = ended(&self.0, is_meant);
        runs.iter().fold(false, |was, run| take(&mut locked(&run.shown).left_on) || was)
    }
}

/// Whether the run is on real devices: that of a run on the demo is its own, and gone with it.
fn is_real(of: &RunOf) -> bool {
    matches!(of.on, ScriptRunOn::Session)
}

/// The ended runs on real devices that `is_meant` picks, the oldest first.
fn ended(kept: &Mutex<Kept>, is_meant: impl Fn(&RunOf) -> bool) -> Vec<Arc<Run>> {
    let runs: Vec<_> = locked(kept).runs.values().filter(|run| is_real(&run.of) && is_meant(&run.of)).cloned().collect();
    runs.into_iter().filter(|run| locked(&run.shown).ended.is_some()).collect()
}

/// Joins `left_on`, what a run of `of` that ends now left on, with what the runs before it left on: a property gets its
/// value from before the first of them, and what an older run of the same script left on too is listed once.
pub(crate) fn join_older(kept: &Mutex<Kept>, of: &RunOf, left_on: &mut LeftOn) {
    if !is_real(of) {
        return;
    }
    // the newest first: each hands on the value it has from those before it
    for older in ended(kept, |_| true).iter().rev() {
        left_on.join(&mut locked(&older.shown).left_on, (older.of.session, older.of.script) == (of.session, of.script));
    }
}
