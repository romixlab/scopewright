//! `session.tab`: the tabs of the window, one per open session (PLAT-8). A tab is a connection of the caller's actor
//! bound to its session, so the session stays open while it holds nothing and the person looks at another. The
//! connection leaves when its session closes, or when a project opened from an empty session takes its place.

use crate::process::Process;
use sw_actors::Connection;
use sw_api_types::{LimitError, SessionId};
use sw_session_api::{SESSIONS_MAX, SessionError};
use sw_session_host::calls::{connection, invalid};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// The first connection number of a tab: below the agents' numbers (`sw_mcp`), above the window's own.
const TAB_FIRST: u32 = 1 << 15;

/// Most tabs: one per open session.
const TABS_MAX: usize = SESSIONS_MAX;

/// One tab.
struct Tab {
    session: SessionId,
    connection: Connection,
    /// Its connection joined; until then nobody misses it.
    is_joined: bool,
}

/// The tabs, one per session, at most [TABS_MAX].
#[derive(Default)]
pub(crate) struct Tabs {
    held: Vec<Tab>,
}

impl Tabs {
    /// The first tab connection no tab holds.
    fn free(&self) -> Option<Connection> {
        (TAB_FIRST..)
            .take(TABS_MAX)
            .map(Connection)
            .find(|free| self.held.iter().all(|tab| tab.connection != *free))
    }

    /// The connection of the tab of session `id`.
    fn of(&self, id: SessionId) -> Option<Connection> {
        self.held.iter().find(|tab| tab.session == id).map(|tab| tab.connection)
    }

    /// Notes that the tab of session `id` joined on `connection`.
    fn joined(&mut self, id: SessionId, connection: Connection) {
        let mut held = self.held.iter_mut();
        if let Some(tab) = held.find(|tab| (tab.session, tab.connection) == (id, connection)) {
            tab.is_joined = true;
        }
    }

    /// Forgets the tabs whose connection is not `connected` any more, as when the agent that kept one left.
    pub(crate) fn follow(&mut self, connected: &[Connection]) {
        self.held.retain(|tab| !tab.is_joined || connected.contains(&tab.connection));
    }

    /// Takes the tab of session `id` out; its connection.
    fn take(&mut self, id: SessionId) -> Option<Connection> {
        let at = self.held.iter().position(|tab| tab.session == id)?;
        Some(self.held.remove(at).connection)
    }
}

/// `session.tab`: keeps a tab of the caller on session `id`; an agent in a tile only on its tile's.
pub(crate) fn asked(process: &Process, cx: &CallContext, id: SessionId) -> Result<(), CallError<SessionError>> {
    if process.seated_in(connection(cx)).is_some_and(|own| own != id) {
        return Err(invalid(0, "an agent in a tile stays on its tile's project"));
    }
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

#[cfg(test)]
mod tests {
    use super::{TAB_FIRST, Tab, Tabs};
    use sw_actors::Connection;
    use sw_api_types::SessionId;

    #[test]
    fn a_new_tab_takes_the_first_free_connection() {
        let mut tabs = Tabs::default();
        assert_eq!(tabs.free(), Some(Connection(TAB_FIRST)));
        let tab = |session, at| Tab {
            session: SessionId(session),
            connection: Connection(TAB_FIRST + at),
            is_joined: at == 0,
        };
        tabs.held.extend([tab(1, 0), tab(3, 2)]);
        assert_eq!(tabs.free(), Some(Connection(TAB_FIRST + 1)), "a closed tab's number is taken again");
        tabs.follow(&[]);
        assert_eq!(
            (tabs.of(SessionId(1)), tabs.of(SessionId(3))),
            (None, Some(Connection(TAB_FIRST + 2))),
            "one that joins stays"
        );
    }
}
