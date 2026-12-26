//! `data.steps`: the steps and readers in use, and a step tried on a table given with the call (AI-41).
//!
//! It only reads. Nothing here allows, adds or looks for a module: [modules_in_use](Process::modules_in_use) has those the
//! person allowed, and of the others their number alone. What a module says goes through [text] before anyone reads it.

mod entries;
mod given;
mod made;
mod options;
mod places;
mod room;
mod text;
mod tries;

pub(crate) use places::Tries;

use crate::gate::{BindingKey, Leave};
use crate::process::Process;
use places::Caller;
use std::borrow::Cow;
use std::sync::Arc;
use sw_actors::FarRefusal;
use sw_api_types::{ActorInfoOwned, ActorKind, Effects};
use sw_data_api::{NewTryOwned, ReaderPageOwned, StepPageOwned, StepRefOwned, StepSettingPageOwned, StepsErrorOwned, TryAnswerOwned};
use sw_modules::{InUse, StartedBy};
use sw_session_api::JobId;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::{CallError, Error};
use ww_si::Index;
use ww_si::units::Item;

/// What a command on steps answers.
type Reply<T> = Result<T, CallError<StepsErrorOwned>>;

/// The command that runs a step, the only one here that starts a program.
pub(crate) const TRYING: &str = "data.steps.try_step";

/// Why a try ends whose program had no network when the call was judged.
const SENDS_NOW: &str = "the program got the network since the call was judged: call again";

/// What the gate leaves for a try it judged as one that sends its data away, in the place of what a device call carries.
const SENDS: &[u8] = b"outbound";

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
        Ok(entries::steps(&self.process.modules_in_use(), from))
    }

    async fn readers(&self, _cx: &CallContext, from: Option<Index<Item, u32>>) -> Reply<ReaderPageOwned> {
        Ok(entries::readers(&self.process.modules_in_use(), from))
    }

    async fn settings(&self, _cx: &CallContext, of: StepRefOwned, from: Option<Index<Item, u32>>) -> Reply<StepSettingPageOwned> {
        let modules = self.process.modules_in_use();
        let groups = entries::groups_of(&modules, &of).map_err(CallError::Api)?;
        let rows = options::rows(&groups).map_err(CallError::Api)?;
        let page = text::page(rows, from);
        Ok(StepSettingPageOwned { settings: page.items, left_out: page.left_out, next: page.next })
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
        let work = work(&self.process.modules_in_use(), new, by).map_err(CallError::Api);
        let sends = work.as_ref().is_ok_and(|work| work.module.has_network);
        // taken for every call, so that no later one finds the leave of one that went no further
        let is_judged_so = is_let(self.process, &key, sends);
        let work = work?;
        if work.module.is_program && self.process.actors.is_far(connection(cx)) {
            return Err(Error::denied(FarRefusal::StartsAProgram.to_string()).into());
        }
        if sends && !is_judged_so {
            return Err(Error::denied(SENDS_NOW.to_owned()).into());
        }
        tries::begin(self.process, &session, Caller::of(&self.process.actors, &me), work).await
    }

    async fn tried(&self, cx: &CallContext, job: JobId) -> Reply<TryAnswerOwned> {
        let me = self.me(cx)?;
        let session = self.process.session(cx)?;
        self.process.tries.answer(&session, job, &me)
    }
}

/// What `new` asks for, checked as far as it goes without the module.
fn work(modules: &InUse, new: NewTryOwned, by: StartedBy) -> Result<tries::Work, StepsErrorOwned> {
    let NewTryOwned { step, inputs, settings, rows } = new;
    let (module, info) = entries::step(modules, &step)?;
    let settings = options::chosen(&entries::groups(module, &info.settings)?, &settings)?;
    let given = given::Given::new(inputs.into_inner())?;
    given.suits(info)?;
    Ok(tries::Work {
        module: module.clone(),
        info: info.clone(),
        step,
        given,
        settings,
        rows: usize::from(rows.get()).min(sw_data_api::TRY_ROWS_SHOWN_MAX),
        by,
    })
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

/// What tells the leave of a call at `path`, judged by `effects`, from that of one that sends nothing away.
pub(crate) fn mark(path: &str, effects: Effects) -> &'static [u8] {
    if path == TRYING && effects.contains(Effects::OUTBOUND) {
        SENDS
    } else {
        &[]
    }
}

/// Whether the gate let the try of `key` run as one that `sends` its data away, or as one that does not: the modules in
/// use may have changed since. One past no gate has no leave.
fn is_let(process: &Process, key: &BindingKey, sends: bool) -> bool {
    let carried = if sends { SENDS } else { &[] };
    let left = locked(&process.bindings).take(key, None, carried);
    matches!(left, Leave::Given(_))
}

/// Whether a try with `args` may run a step of a program with the network. One that does not say its module may run any.
fn sends(modules: &InUse, args: Option<&str>) -> bool {
    let named = args.and_then(named);
    let mut modules = modules.steps.iter().filter(|module| module.has_network);
    modules.any(|module| named.as_ref().is_none_or(|named| module.id == *named))
}

/// The module that the call at `path` tries a step of, by its arguments as text, `args`; `None` for any other call.
pub(crate) fn module_of<'a>(path: &str, args: impl FnOnce() -> Option<Cow<'a, str>>) -> Option<String> {
    if path == TRYING {
        args().and_then(|args| named(&args))
    } else {
        None
    }
}

/// The module that the arguments `args` of a try name.
fn named(args: &str) -> Option<String> {
    let args: serde_json::Value = serde_json::from_str(args).ok()?;
    let module = args.get("new")?.get("step")?.get("module")?.as_str()?;
    // the command takes no longer one
    (module.len() <= sw_data_api::STEP_ID_MAX).then(|| module.to_owned())
}
