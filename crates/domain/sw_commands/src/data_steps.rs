//! `data.steps`: the steps and readers in use, and a step tried on a table given with the call (AI-41).
//!
//! It only reads. Nothing here allows, adds or looks for a module: [modules_in_use](Process::modules_in_use) has those the
//! person allowed. [sw_step_tries] lists, checks and runs; here are who may try, the job of a try and its place among the others.

use crate::gate::{BindingKey, Leave};
use crate::process::Process;
use crate::sending::{SENDS_NOW, carried};
use crate::state::Session;
use std::sync::Arc;
use sw_actors::{FarRefusal, Refusal};
use sw_api_types::{ActorInfoOwned, ActorKind, Effects, SessionSpan};
use sw_data_api::{
    NewTryOwned, ReaderPageOwned, RecipesErrorOwned, StepPageOwned, StepRefOwned, StepSettingPageOwned, StepsErrorOwned, TryAnswerOwned,
};
use sw_data_jobs::{Came, NewTry, NotBegun, Stands, Tries, caller_of};
use sw_jobs::Ended;
use sw_modules::{InUse, StartedBy, Stopping};
use sw_session_api::JobId;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_step_tries::{Outcome, Room, Tell, Work, broke_off};
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::{CallError, Error};
use ww_si::Index;
use ww_si::units::Item;

/// What a command on steps answers.
type Reply<T> = Result<T, CallError<StepsErrorOwned>>;

/// The command that runs a step, the only one here that starts a program.
pub(crate) const TRYING: &str = "data.steps.try_step";
/// The name of a try's work, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const TASK: &str = "sw-try-step";
/// How long the call of a short try waits for its answer; one that lasts longer is a job as any other.
pub(crate) const AT_ONCE_WAIT_MAX: SessionSpan = SessionSpan::new(3_000_000_000);
/// Why the job failed. A job's error is read as words of the app, so those of the module are in `data.steps.tried` alone.
const FAILED: &str = "the step made nothing: `data.steps.tried` says why";

/// What a try in a session comes to.
#[derive(Clone)]
pub(crate) enum Tried {
    /// One of a step.
    Step(Outcome),
    /// One of a recipe, or a run that kept its result.
    Recipe(crate::data_recipes::Outcome),
    /// Its work panicked.
    BrokeOff,
}

/// The tries of the process.
pub(crate) type AllTries = Tries<Session, Tried>;

impl Came for Tried {
    fn broke_off() -> Self {
        Self::BrokeOff
    }

    fn ended(&self) -> Ended<'static> {
        match self {
            Self::Step(Ok(_)) | Self::Recipe(Ok(_)) => Ended::Done,
            Self::Step(Err(StepsErrorOwned::Stopped)) | Self::Recipe(Err(RecipesErrorOwned::Stopped)) => Ended::Cancelled,
            Self::Step(Err(_)) => Ended::Failed(FAILED),
            Self::Recipe(Err(_)) | Self::BrokeOff => Ended::Failed(crate::data_recipes::FAILED),
        }
    }
}

/// Where a try stands, as its command answers it.
fn answer(stands: Stands<Tried>) -> Reply<TryAnswerOwned> {
    match stands {
        Stands::Working(job, done) => Ok(TryAnswerOwned::Working { job, done }),
        Stands::Came(Tried::Step(outcome)) => outcome.map(TryAnswerOwned::Made).map_err(CallError::Api),
        Stands::Came(Tried::BrokeOff) => broke_off().map(TryAnswerOwned::Made).map_err(CallError::Api),
        // `data.recipes.tried` answers that one
        Stands::Came(Tried::Recipe(_)) => Err(CallError::Api(StepsErrorOwned::UnknownTry)),
    }
}

fn not_begun(error: &NotBegun) -> CallError<StepsErrorOwned> {
    match error {
        NotBegun::Busy => CallError::Api(StepsErrorOwned::Busy),
        NotBegun::Stopped => Error::denied(Refusal::Stopped.to_string()).into(),
        NotBegun::Thread(_) => Error::unavailable(error.to_string()).into(),
    }
}

/// The area `data.steps` of a caller.
pub struct StepsLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> StepsLevel<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// Who the caller of `cx` is.
    fn me(&self, cx: &CallContext) -> Reply<ActorInfoOwned> {
        let me = self.process.actors.me(connection(cx));
        Ok(me.map_err(|unknown| Error::denied(unknown.to_string()))?)
    }
}

impl sw_data_api::Steps for StepsLevel<'_> {
    async fn list(&self, _cx: &CallContext, from: Option<Index<Item, u32>>) -> Reply<StepPageOwned> {
        Ok(sw_step_tries::steps(&self.process.modules_in_use(), from))
    }

    async fn readers(&self, _cx: &CallContext, from: Option<Index<Item, u32>>) -> Reply<ReaderPageOwned> {
        Ok(sw_step_tries::readers(&self.process.modules_in_use(), from))
    }

    async fn settings(&self, _cx: &CallContext, of: StepRefOwned, from: Option<Index<Item, u32>>) -> Reply<StepSettingPageOwned> {
        sw_step_tries::settings(&self.process.modules_in_use(), &of, from).map_err(CallError::Api)
    }

    async fn try_step(&self, cx: &CallContext, new: NewTryOwned) -> Reply<TryAnswerOwned> {
        let me = self.me(cx)?;
        let session = self.process.session(cx)?;
        let by = if me.kind == ActorKind::Person {
            StartedBy::Person
        } else {
            StartedBy::Other
        };
        let key = BindingKey::of(cx, Access::Call, TRYING).with_module(new.step.module.as_str());
        let work = Work::new(&self.process.modules_in_use(), new, by).map_err(CallError::Api);
        let sends = work.as_ref().is_ok_and(|work| work.module().has_network);
        // taken for every call, so that no later one finds the leave of one that went no further
        let is_judged_so = is_let(self.process, &key, sends);
        let work = work?;
        if work.module().is_program && self.process.actors.is_far(connection(cx)) {
            return Err(Error::denied(FarRefusal::StartsAProgram.to_string()).into());
        }
        if sends && !is_judged_so {
            return Err(Error::denied(SENDS_NOW.to_owned()).into());
        }
        let process = self.process;
        let caller = caller_of(&process.actors, &me);
        let new = NewTry {
            command: TRYING,
            task: TASK,
            caller,
            goes_on: &|actor| process.actors.goes_on(actor),
        };
        let memory = process.tries.memory();
        let is_short = work.is_short();
        let run = move |stopping: &Stopping, tell: Tell<'_>| Tried::Step(work.run(&Room::new(&memory, caller), stopping, tell));
        let stands = if is_short {
            let late = process.clock.sleep_until(process.clock.now() + AT_ONCE_WAIT_MAX);
            process.tries.begin_short(&session, &new, late, run).await
        } else {
            process.tries.begin(&session, &new, run)
        };
        answer(stands.map_err(|error| not_begun(&error))?)
    }

    async fn tried(&self, cx: &CallContext, job: JobId) -> Reply<TryAnswerOwned> {
        let me = self.me(cx)?;
        let session = self.process.session(cx)?;
        let stands = self.process.tries.answer(&session, job, &me);
        answer(stands.ok_or(CallError::Api(StepsErrorOwned::UnknownTry))?)
    }
}

/// The effects the call of `cx` at `path` is judged by: those it has so far, `effects`, and outbound where it gives the data
/// to a program that can open connections. A caller on another PC starts none, so the person is not asked for it. `args`
/// are its arguments as text, none where they are not known whole.
pub(crate) fn judged<'a>(
    process: &Process,
    cx: &CallContext,
    (effects, path): (Effects, &str),
    args: impl FnOnce() -> Option<&'a str>,
) -> Effects {
    if path == TRYING && !process.actors.is_far(connection(cx)) && sends(&process.modules_in_use(), args()) {
        effects.union(Effects::OUTBOUND)
    } else {
        effects
    }
}

/// Whether the gate let the try of `key` run as one that `sends` its data away, or as one that does not: the modules in
/// use may have changed since. One past no gate has no leave.
pub(crate) fn is_let(process: &Process, key: &BindingKey, sends: bool) -> bool {
    let left = locked(&process.bindings).take(key, None, carried(sends));
    matches!(left, Leave::Given(_))
}

/// Whether a try with `args` may run a step of a program with the network. One that does not say its module may run any.
fn sends(modules: &InUse, args: Option<&str>) -> bool {
    let named = args.and_then(named);
    let mut modules = modules.steps.iter().filter(|module| module.has_network);
    modules.any(|module| named.as_ref().is_none_or(|named| module.id == *named))
}

/// The module that the arguments `args` of a try name.
pub(crate) fn named(args: &str) -> Option<String> {
    let args: serde_json::Value = serde_json::from_str(args).ok()?;
    let module = args.get("new")?.get("step")?.get("module")?.as_str()?;
    // the command takes no longer one
    (module.len() <= sw_data_api::STEP_ID_MAX).then(|| module.to_owned())
}
