//! A call of a module as it is made: checked again, agreed to, and run once as a job.

use super::judged::Judged;
use super::{CALLING, Reply, call_off, clicked_on};
use crate::host::DataHost;
use crate::steps::{AT_ONCE_WAIT_MAX, not_begun};
use crate::tried::{CallOutcome, Tried};
use eventfull_call_api::{CallDoneOwned, CallFaultOwned};
use eventfull_call_host::{Agreed, Asks, CallFailed, CallOff, PersonsYes, Ready};
use eventfull_module_host::ShownReport;
use std::sync::Arc;
use sw_api_types::ActorKind;
use sw_calls::{Binding, BindingKey, Leave, caller};
use sw_data_api::{ModuleCallErrorOwned, NewModuleCallOwned};
use sw_data_jobs::{NewTry, Stands, caller_of};
use sw_modules::{CallRun, CallUndone, StartedBy, Stopping};
use sw_step_tries::{Done, Tell, WORKING, said};
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::{CallError, Error};

/// The name of a call's work.
const TASK: &str = "sw-call-module";
/// Why a call ends whose module, or what it may do, is another than the gate judged.
const CHANGED: &str = "the module changed since the call was judged, and nothing was done: call again";

/// Makes the call `new` of the caller of `cx`, and answers where it stands.
pub(super) async fn call_module(process: &Arc<impl DataHost>, cx: &CallContext, new: NewModuleCallOwned) -> Reply<Stands<Tried>> {
    let me = caller(process.actors(), cx)?;
    let session = process.session_of(cx)?;
    let is_person = me.kind == ActorKind::Person;
    let modules = process.modules_in_use();
    let chosen = Judged::of(&modules, (new.entry.module.as_str(), new.entry.id.as_str()), is_person);
    let key = BindingKey::of(cx, Access::Call, CALLING).with_module(new.entry.module.as_str());
    // taken for every call, so that no later one finds the leave of one that went no further
    let left = process.leaves().take(&key, None, &chosen.as_ref().map(Judged::mark).unwrap_or_default());
    let chosen = chosen.ok_or(CallError::Api(ModuleCallErrorOwned::NoSuchEntry))?;
    let Leave::Given(leave) = left else {
        return Err(Error::denied(CHANGED.to_owned()).into());
    };
    let clicked = clicked_on(process, cx, &*session, new.on).await?;
    let ready = chosen.module.ready(chosen.entry, clicked).map_err(call_off)?;
    let agreed = agreed(ready, chosen.asks(), &leave).map_err(call_off)?;
    let new = NewTry {
        command: CALLING,
        task: TASK,
        caller: caller_of(process.actors(), &me),
        goes_on: &|actor| process.actors().goes_on(actor),
    };
    let module = chosen.module.clone();
    let by = if is_person { StartedBy::Person } else { StartedBy::Other };
    let run = move |stopping: &Stopping, tell: Tell<'_>| {
        let mut on_report = |report: ShownReport| {
            // its words stay out of the job, whose texts are read as those of the app
            if let Some(done) = report.done {
                let done = u16::try_from(done.get() / 1_000).unwrap_or(1_000);
                tell(Done::try_new(done).unwrap_or(Done::bounded(1_000)), WORKING);
            }
        };
        let run = CallRun {
            by,
            stopping: Arc::clone(stopping),
            agreed,
            on_report: &mut on_report,
        };
        Tried::Called(outcome(module.call(run)))
    };
    let late = process.clock().sleep_until(process.clock().now() + AT_ONCE_WAIT_MAX);
    let begun = process.desk().tries.begin_short(&session, &new, late, run).await;
    begun.map_err(|error| not_begun(&error, ModuleCallErrorOwned::Busy))
}

/// The call `ready`, agreed to where the app `asks` before it or its contract does.
///
/// The one place where the app makes a person's yes: `leave` is what the gate left for this very call, and only a person answers
/// what the gate asks. It was taken out, so it serves once.
///
/// # Errors
///
/// [CallOff::NotAgreed]: no person agreed to this call.
fn agreed(ready: Ready, asks: bool, leave: &Binding) -> Result<Agreed, CallOff> {
    if !asks && ready.asks() == Asks::Nothing {
        return ready.unasked();
    }
    if !leave.is_a_persons() {
        return Err(CallOff::NotAgreed);
    }
    Ok(ready.agreed(PersonsYes::by_the_person()))
}

/// What came of a call, told so that nobody takes what may be half done for nothing done.
fn outcome(made: Result<CallDoneOwned, CallUndone>) -> CallOutcome {
    made.map(|done| said(&done.said)).map_err(|undone| match undone {
        CallUndone::NotStarted(cause) => untouched(&cause.to_string()),
        CallUndone::Lost(cause) => unsure(&cause.to_string()),
        CallUndone::Withdrawn => unsure("Scopewright withdrew the program while it worked, and ended it"),
        CallUndone::Failed(error) => came_to_nothing(error),
    })
}

/// What the app's side of a call says of its end, told the same way.
fn came_to_nothing(error: CallFailed) -> ModuleCallErrorOwned {
    let failed = |why: &str| ModuleCallErrorOwned::Failed { says_reason: said(why) };
    match error {
        CallFailed::Cancelled { sent } => ModuleCallErrorOwned::Stopped { is_sent: sent },
        CallFailed::NotStarted(cause) => untouched(&cause.to_string()),
        CallFailed::Refused(CallFaultOwned::Failed { why }) => failed(&why),
        CallFailed::Refused(fault @ CallFaultOwned::Newer(_)) => failed(&fault.to_string()),
        CallFailed::Lost(ended) => unsure(&with_last_words(&ended.to_string(), &ended.said)),
        CallFailed::Unreadable { why } => unsure(&format!("its answer cannot be read: {why}")),
        error if error.is_untouched() => untouched(&error.to_string()),
        error => unsure(&error.to_string()),
    }
}

/// Why a module ended, `how`, with what it wrote to its standard error before, where that is anything.
fn with_last_words(how: &str, wrote: &str) -> String {
    match wrote.trim() {
        "" => how.to_owned(),
        wrote => format!("{how}; it wrote: {wrote}"),
    }
}

/// Nothing was done, because of `why`.
fn untouched(why: &str) -> ModuleCallErrorOwned {
    ModuleCallErrorOwned::Untouched { says_reason: said(why) }
}

/// Nobody knows what was done, because of `why`.
fn unsure(why: &str) -> ModuleCallErrorOwned {
    ModuleCallErrorOwned::Unsure { says_reason: said(why) }
}

#[cfg(test)]
mod tests {
    use super::outcome;
    use eventfull_call_api::{CallDoneOwned, CallFaultOwned};
    use eventfull_call_host::CallFailed;
    use sw_data_api::ModuleCallErrorOwned;
    use sw_modules::CallUndone;

    fn error(undone: CallUndone) -> ModuleCallErrorOwned {
        outcome(Err(undone)).expect_err("it came to nothing")
    }

    #[test]
    fn what_may_be_half_done_is_never_told_as_nothing_done() {
        let done = outcome(Ok(CallDoneOwned { said: "4 pages are erased.".to_owned() }));
        assert_eq!(done.expect("done").as_str(), "4 pages are erased.");

        let unreadable = CallUndone::Failed(CallFailed::Unreadable { why: "cut".to_owned() });
        for undone in [CallUndone::Withdrawn, CallUndone::Lost("it broke".into()), unreadable] {
            let error = error(undone);
            assert!(matches!(error, ModuleCallErrorOwned::Unsure { .. }), "{error:?}");
            assert!(
                error.to_string().starts_with("nobody knows how far the call got, and it is not sent again"),
                "{error}"
            );
        }
        let failed = CallFaultOwned::Failed { why: "no page".to_owned() };
        assert!(matches!(
            error(CallUndone::Failed(CallFailed::Refused(failed))),
            ModuleCallErrorOwned::Failed { .. }
        ));
        let sent = error(CallUndone::Failed(CallFailed::Cancelled { sent: true }));
        assert_eq!(sent, ModuleCallErrorOwned::Stopped { is_sent: true });
    }

    #[test]
    fn what_was_not_sent_is_told_as_nothing_done() {
        for undone in [CallUndone::NotStarted("not allowed".into()), CallUndone::Failed(CallFailed::Busy)] {
            let error = error(undone);
            assert!(matches!(error, ModuleCallErrorOwned::Untouched { .. }), "{error:?}");
        }
    }
}
