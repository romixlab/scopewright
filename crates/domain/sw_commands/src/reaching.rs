//! The commands that reach past the caller's own project, which ask the person whatever the policy allows, and the
//! projects a caller sees.

use crate::calls::connection;
use crate::process::Process;
use sw_api_types::SessionId;
use wire_weaver::CallContext;

/// The commands that open a project or show those of others: an agent on another PC asks first (AI-32).
const OPENING: [&str; 2] = ["session.open", "session.compare"];

/// Whether the call at `path` of the caller of `cx` asks the person even where the policy allows it.
pub(crate) fn asks(process: &Process, cx: &CallContext, path: &str) -> bool {
    OPENING.contains(&path) && process.actors.is_far(connection(cx))
}

/// The one project the caller of `cx` sees, for an agent on another PC and its scripts; `None` for a caller who sees all.
pub(crate) fn only(process: &Process, cx: &CallContext) -> Option<SessionId> {
    let connection = connection(cx);
    process.actors.is_far(connection).then(|| process.session(cx).id)
}

/// Whether the caller of `cx` sees that project `id` is open.
pub(crate) fn sees(process: &Process, cx: &CallContext, id: SessionId) -> bool {
    only(process, cx).is_none_or(|own| own == id)
}
