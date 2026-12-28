//! The bench run of a project as it stands: whose it is, whether it is to stop, and what is told of it. [crate::bench]
//! runs it.

use std::sync::Mutex;
use sw_api_types::{ActorId, RunId, TimeRange};
use sw_script_api::{BenchStateOwned, BenchStepOwned};
use sw_session_host::lock::locked;
use sw_session_host::nudge::Nudge;
use ww_si::Millis;

/// The bench run of a project: the one that goes on, and how the last one went.
#[derive(Debug, Default)]
pub(crate) struct Bench {
    pub(crate) state: Mutex<State>,
    /// Wakes the task of the run.
    pub(crate) nudge: Nudge,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    /// Whose run goes on; `None` while none does.
    by: Option<ActorId>,
    is_stopped: bool,
    pub(crate) told: Option<Told>,
}

/// What [crate::bench::report] tells.
#[derive(Clone, Debug)]
pub(crate) struct Told {
    pub(crate) span: TimeRange,
    pub(crate) late_max: Millis<u32>,
    pub(crate) state: BenchStateOwned,
    pub(crate) run: Option<RunId>,
    pub(crate) steps: Vec<BenchStepOwned>,
}

impl Bench {
    /// Stops the run that goes on.
    pub(crate) fn stop(&self) {
        {
            let mut state = locked(&self.state);
            state.is_stopped = state.by.is_some();
        }
        self.nudge.nudge();
    }

    /// Stops the run that goes on when `actor` asked for it.
    pub(crate) fn stop_of(&self, actor: ActorId) {
        let is_theirs = locked(&self.state).by == Some(actor);
        if is_theirs {
            self.stop();
        }
    }

    /// Whether a run goes on: play starts no entry of the project meanwhile.
    pub(crate) fn holds(&self) -> bool {
        locked(&self.state).by.is_some()
    }

    pub(crate) fn is_stopped(&self) -> bool {
        locked(&self.state).is_stopped
    }

    /// Takes the bench for a run of `by`; false while one goes on.
    pub(crate) fn take(&self, by: ActorId) -> bool {
        let mut state = locked(&self.state);
        if state.by.is_some() {
            return false;
        }
        (state.by, state.is_stopped) = (Some(by), false);
        true
    }

    /// Gives the bench back. A run that did not say how it ended was cut off.
    pub(crate) fn free(&self) {
        let mut state = locked(&self.state);
        (state.by, state.is_stopped) = (None, false);
        if let Some(told) = &mut state.told
            && told.state == BenchStateOwned::Running
        {
            told.state = BenchStateOwned::Stopped;
        }
    }

    /// Changes what is told of the run.
    pub(crate) fn tell(&self, change: impl FnOnce(&mut Told)) {
        if let Some(told) = &mut locked(&self.state).told {
            change(told);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Bench;
    use sw_api_types::ActorId;

    #[test]
    fn a_bench_takes_one_run_and_stops_it_for_its_own_actor() {
        let bench = Bench::default();
        let (mine, other) = (ActorId(1), ActorId(2));
        bench.stop();
        assert!(bench.take(mine) && !bench.is_stopped(), "a stop before it means another run");
        assert!(!bench.take(other), "one goes on");
        bench.stop_of(other);
        assert!(!bench.is_stopped());
        bench.stop_of(mine);
        assert!(bench.is_stopped() && bench.holds(), "it holds until it ended");
        bench.free();
        assert!(!bench.holds() && bench.take(other));
    }
}
