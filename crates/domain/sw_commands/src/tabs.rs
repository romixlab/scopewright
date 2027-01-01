//! `session.tab`: the tabs of the window, one per open session (PLAT-8). A tab is a connection of the caller's actor
//! bound to its session, so the session stays open while it holds nothing and the person looks at another. The
//! connection leaves when its session closes, or when a project opened from an empty session takes its place.

use crate::process::Process;
use crate::process::tabs::TABS_MAX;
use crate::process::tabs::Tab;
use sw_api_types::{LimitError, SessionId};
use sw_session_api::SessionError;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// `session.tab`: keeps a tab of the caller on session `id`; an agent or a script only on the project of the call.
pub(crate) fn asked(process: &Process, cx: &CallContext, id: SessionId) -> Result<(), CallError<SessionError>> {
    crate::attaching::own_alone(process, cx, id)?;
    tab(process, cx, id)
}

/// Keeps a tab of the caller on session `id`; see the module.
pub(crate) fn tab(process: &Process, cx: &CallContext, id: SessionId) -> Result<(), CallError<SessionError>> {
    if process.with_sessions(|sessions| sessions.get(id).is_none()) {
        return Err(invalid(0, "no such session"));
    }
    // The person's tab keeps the session open and an agent's does not, so it takes that one's place.
    let held = locked(&process.tabs).of(id);
    if held.is_some_and(|held| !process.is_person(held)) && process.is_person(connection(cx)) {
        end(process, id);
    }
    let tab = {
        let mut tabs = locked(&process.tabs);
        if tabs.of(id).is_some() {
            return Ok(());
        }
        let max = u32::try_from(TABS_MAX).expect("the limit fits u32");
        let free = tabs.free().ok_or(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }))?;
        tabs.held.push(Tab { session: id, connection: free, is_joined: false });
        free
    };
    if let Err(error) = process.actors.also_on(connection(cx), tab) {
        locked(&process.tabs).take(id);
        return Err(Error::internal(format!("a tab's connection does not join: {error}")).into());
    }
    if process.with_sessions(|sessions| sessions.bind(tab, id, false)).is_none() {
        end(process, id);
        return Err(invalid(0, "the session closed meanwhile"));
    }
    locked(&process.tabs).joined(id, tab);
    // Whoever keeps it may have left before it was noted as joined.
    let connected = process.actors.connections();
    locked(&process.tabs).follow(&connected);
    Ok(())
}

/// Ends the tab of session `id`, if it has one: its connection leaves.
pub(crate) fn end(process: &Process, id: SessionId) {
    let held = locked(&process.tabs).take(id);
    if let Some(connection) = held {
        process.actors.leave(connection);
    }
}
