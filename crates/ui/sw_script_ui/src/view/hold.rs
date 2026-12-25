//! A run the person held while it waits for a command: the app says `Calling` until the command answered, and only then
//! that the run is paused.

use sw_script_api::{ScriptRunId, ScriptRunOwned, ScriptRunStateOwned};
use ww_si::Count;
use ww_si::units::Step;

/// A hold the app does not tell yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Hold {
    run: ScriptRunId,
    /// The steps of the run in the call it is held in; `None` until it was told of since.
    at: Option<Count<Step, u64>>,
}

impl Hold {
    pub(super) fn new(run: ScriptRunId) -> Self {
        Self { run, at: None }
    }

    /// The hold once `run` was told. It is over as soon as the app says more than that the same call goes on: a held run
    /// makes no step, and any other state tells by itself whether the run is paused.
    pub(super) fn after(self, run: &ScriptRunOwned) -> Option<Self> {
        let is_calling =
            run.run == self.run && matches!(run.state, ScriptRunStateOwned::Calling { .. } | ScriptRunStateOwned::Asking { .. });
        let is_same_call = self.at.is_none_or(|at| at == run.steps);
        (is_calling && is_same_call).then_some(Self { run: self.run, at: Some(run.steps) })
    }
}
