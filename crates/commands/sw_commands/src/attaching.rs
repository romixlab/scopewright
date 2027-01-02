//! Which session a caller is on, and how it goes to another one (PLAT-8, AI-27).

use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::SessionId;
use sw_session_api::SessionError;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Refuses session `id` to a call of an agent or a script that is for another project.
pub(crate) fn own_alone(process: &Process, cx: &CallContext, id: SessionId) -> Reply<()> {
    if process.is_person(connection(cx)) || process.session(cx)?.id == id {
        return Ok(());
    }
    Err(invalid(
        0,
        "that is another project than this call is for: name it as `project`, or make it your default with session.attach",
    ))
}

/// Takes the caller of `cx` to session `id`: a person's window shows it, for an agent or a script it is the default from now
/// on.
pub(crate) fn attach(process: &Process, cx: &CallContext, id: SessionId) -> Reply<()> {
    let connection = connection(cx);
    let gone = if process.is_person(connection) {
        process.attach(connection, id)
    } else {
        process.open_project(id).and_then(|(to, _)| locked(&process.works).go(connection, to))
    };
    gone.ok_or_else(|| invalid(0, "no such session: session.list names the open ones"))
}

/// Shows the person of `cx` session `id`, which they made or opened; an agent or a script stays where it is.
pub(crate) fn enter(process: &Process, cx: &CallContext, id: SessionId) -> Reply<()> {
    if process.is_person(connection(cx)) {
        attach(process, cx, id)
    } else {
        Ok(())
    }
}

/// The session the person of `cx` is about to leave; `None` for an agent or a script, which stays.
pub(crate) fn leaving(process: &Process, cx: &CallContext) -> Option<Arc<Session>> {
    let connection = connection(cx);
    process.is_person(connection).then(|| process.window_session(connection))
}
