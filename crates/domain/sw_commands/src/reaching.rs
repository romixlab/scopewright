//! The commands that reach past the caller's own project, which ask the person whatever the policy allows.

use crate::calls::connection;
use crate::process::Process;
use wire_weaver::CallContext;

/// The commands that open a project or show those of others: an agent on another PC asks first (AI-32).
const OPENING: [&str; 2] = ["session.open", "session.compare"];

/// Whether the call at `path` of the caller of `cx` asks the person even where the policy allows it.
pub(crate) fn asks(process: &Process, cx: &CallContext, path: &str) -> bool {
    OPENING.contains(&path) && process.actors.is_far(connection(cx))
}
