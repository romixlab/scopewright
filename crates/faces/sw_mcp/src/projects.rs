//! The project of a tool call (AI-25): the one its `project` names, else the caller's default, fixed before anything of the call
//! runs. The answer says which it was, in a block of its own; the first one also says what is open.

use crate::FaceError;
use core::sync::atomic::{AtomicBool, Ordering};
use rmcp::model::ContentBlock;
use serde_json::{Map, Value, json};
use sw_api_types::SessionId;
use sw_commands::{CallProject, Commands};
use wire_weaver::{CallContext, ConnectionId};

/// The argument that names the project of a call.
pub(crate) const PROJECT: &str = "project";

/// The `project` of `object`, a tool's arguments or an element of a batch; `None` when it names none.
pub(crate) fn named(object: &Map<String, Value>) -> Result<Option<SessionId>, FaceError> {
    let Some(project) = object.get(PROJECT).filter(|project| !project.is_null()) else {
        return Ok(None);
    };
    let number = project.as_u64().and_then(|number| u32::try_from(number).ok());
    let number = number.ok_or(FaceError::Request("`project` is the number of an open project, the `id` of `session.list`"))?;
    Ok(Some(SessionId(number)))
}

/// The schema of `project`.
pub(crate) fn schema() -> Value {
    json!({
        "type": "integer",
        "minimum": 1,
        "description": "An open project, an `id` of `session.list`; else your default."
    })
}

/// A call with its project fixed.
pub(crate) struct Fixed {
    pub(crate) cx: CallContext,
    /// `None` for a call that names none, from a caller whose default closed: the gate refuses it unless it needs none.
    pub(crate) project: Option<CallProject>,
}

/// The projects of one client's calls.
pub(crate) struct Projects<'a> {
    pub(crate) commands: &'a Commands,
    pub(crate) connection: ConnectionId,
    /// The client was told what is open.
    pub(crate) greeted: &'a AtomicBool,
}

impl Projects<'_> {
    /// The call of `cx` for the project `object` names, else for the caller's default.
    pub(crate) fn fix(&self, cx: &CallContext, object: &Map<String, Value>) -> Result<Fixed, FaceError> {
        let project = self.commands.call_project(self.connection, named(object)?).map_err(FaceError::Call)?;
        let cx = project.as_ref().map_or(*cx, |project| project.fixed(cx));
        Ok(Fixed { cx, project })
    }

    /// What an answer says beside it: the project it is of, and in the first one what is open. `None` for nothing to say.
    pub(crate) fn note(&self, project: Option<&CallProject>) -> Option<ContentBlock> {
        let of = project.map(|project| format!("Project of this call: {} {:?}.", project.session().0, project.name()));
        let greets = !self.greeted.swap(true, Ordering::Relaxed);
        let open = greets.then(|| format!("Open: {}. Name another one with `project`.", self.commands.projects_told()));
        let said: Vec<String> = of.into_iter().chain(open).collect();
        (!said.is_empty()).then(|| ContentBlock::text(said.join(" ")))
    }
}

#[cfg(test)]
mod tests {
    use super::named;
    use serde_json::{Value, json};
    use sw_api_types::SessionId;

    #[test]
    fn a_project_is_a_number_or_nothing() {
        let of = |object: Value| named(object.as_object().expect("an object")).map_err(|error| error.to_string());
        assert_eq!(of(json!({ "project": 3 })), Ok(Some(SessionId(3))));
        assert_eq!(of(json!({ "project": null })), Ok(None));
        assert_eq!(of(json!({})), Ok(None));
        for bad in [json!("3"), json!(-1), json!(1.5), json!(u64::MAX)] {
            assert!(of(json!({ "project": bad })).is_err(), "never a silent default for {bad}");
        }
    }
}
