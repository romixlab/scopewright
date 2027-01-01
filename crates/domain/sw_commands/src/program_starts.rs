//! The start of a program over a track (DEC-7), as the gate judges it: one that can open connections gets the track's data,
//! so the call counts as one that sends data out, and the command looks again at what the gate let run.

use crate::gate::{BindingKey, Leave};
use crate::process::Process;
use crate::sending::{SENDS_NOW, carried};
use sw_analyses_api::{AnalysisSettingsOwned, PROGRAM_ID_MAX};
use sw_api_types::Effects;
use sw_modules::InUse;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::Error;

/// The command that starts an analysis over a whole track.
pub(crate) const START: &str = "session.analyses.start";
/// The command that starts one over a span.
pub(crate) const START_SPAN: &str = "session.analyses.start_span";

/// Whether the call at `path` may start a program over a track.
pub(crate) fn is_one(path: &str) -> bool {
    path == START || path == START_SPAN
}

/// The effects the call at `path` is judged by: those it has so far, `effects`, and outbound where it gives a track's data
/// to a program that can open connections. `args` are its arguments as text, none where they are not known whole.
pub(crate) fn judged<'a>(process: &Process, (effects, path): (Effects, &str), args: impl FnOnce() -> Option<&'a str>) -> Effects {
    if is_one(path) && sends(&process.modules_in_use(), args()) {
        effects.union(Effects::OUTBOUND)
    } else {
        effects
    }
}

/// Whether a start with `args` may run a program with the network. One whose arguments are not known may run any.
fn sends(modules: &InUse, args: Option<&str>) -> bool {
    let read = args.and_then(|args| serde_json::from_str::<serde_json::Value>(args).ok());
    let Some(read) = read else {
        return modules.pipelines.iter().any(|module| module.has_network);
    };
    program_of(&read).is_some_and(|program| has_network(modules, program))
}

/// Whether the program `id` can open connections.
fn has_network(modules: &InUse, id: &str) -> bool {
    modules.pipelines.iter().any(|module| module.has_network && module.id == id)
}

/// The program the arguments `args` of a start name; `None` for an analysis of another kind.
fn program_of(args: &serde_json::Value) -> Option<&str> {
    args.get("settings")?.get("Program")?.get("program")?.as_str()
}

/// The program that the arguments `args` of a start name.
pub(crate) fn named(args: &str) -> Option<String> {
    let args: serde_json::Value = serde_json::from_str(args).ok()?;
    // the command takes no longer one
    program_of(&args).filter(|program| program.len() <= PROGRAM_ID_MAX).map(str::to_owned)
}

/// Takes what let the caller of `cx` start an analysis at `path` with `settings`, of any kind, so that no later call finds
/// it: whether the program it starts may be one with the network.
///
/// # Errors
///
/// The program has the network now, and the gate judged the call as one that keeps the data here.
pub(crate) fn let_start(process: &Process, cx: &CallContext, path: &str, settings: &AnalysisSettingsOwned) -> Result<bool, Error> {
    let key = BindingKey::of(cx, Access::Call, path);
    let AnalysisSettingsOwned::Program(settings) = settings else {
        drop(locked(&process.bindings).take(&key, None, carried(false)));
        return Ok(false);
    };
    let program = settings.program.as_str();
    let sends = has_network(&process.modules_in_use(), program);
    let left = locked(&process.bindings).take(&key.with_module(program), None, carried(sends));
    if sends && !matches!(left, Leave::Given(_)) {
        return Err(Error::denied(SENDS_NOW.to_owned()));
    }
    Ok(sends)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_names_its_program_and_an_analysis_of_another_kind_none() {
        let program = r#"{"track":{},"lane":null,"settings":{"Program":{"program":"tool","pipeline":"edges","settings":""}}}"#;
        assert_eq!(named(program).as_deref(), Some("tool"));
        assert_eq!(named(r#"{"track":{},"lane":null,"settings":{"Bursts":{"channel":0}}}"#), None);
    }

    #[test]
    fn only_the_starts_are_looked_at_again() {
        assert!(is_one("session.analyses.start") && is_one("session.analyses.start_span"));
        assert!(!is_one("session.analyses.recompute"), "it refuses a program with the network");
    }
}
