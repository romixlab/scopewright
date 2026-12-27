//! `scripts.start`: the start page's script.

use sw_script_api::{FINDINGS_MAX, FindingOwned, SCRIPT_TEXT_MAX, ScriptsError, StartChoiceOwned, StartPageOwned};
use sw_session_host::refused_unbuilt;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The `scripts.start` commands.
#[derive(Clone, Copy, Debug)]
pub struct StartArea;

impl sw_script_api::Start for StartArea {
    async fn get(&self, _cx: &CallContext) -> Result<StartPageOwned, CallError<ScriptsError>> {
        refused_unbuilt!("scripts.start.get", None)
    }

    async fn check(
        &self,
        _cx: &CallContext,
        _text: MaxLen<String, SCRIPT_TEXT_MAX>,
    ) -> Result<MaxLen<Vec<FindingOwned>, FINDINGS_MAX>, CallError<ScriptsError>> {
        refused_unbuilt!("scripts.start.check", Some("`scripts.check` checks a script of the project."))
    }

    async fn try_out(&self, _cx: &CallContext, _text: MaxLen<String, SCRIPT_TEXT_MAX>) -> Result<(), CallError<ScriptsError>> {
        refused_unbuilt!("scripts.start.try_out", Some("`scripts.run` with `Demo` runs a script of the project on the demo."))
    }

    async fn set(&self, _cx: &CallContext, _page: StartChoiceOwned) -> Result<(), CallError<ScriptsError>> {
        refused_unbuilt!("scripts.start.set", None)
    }
}
