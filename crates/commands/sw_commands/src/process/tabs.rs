//! The tabs of the window, one per open session, by the connection each keeps (PLAT-8): see [crate::tabs].

use sw_actors::Connection;
use sw_api_types::SessionId;
use sw_session_api::SESSIONS_MAX;

/// The first connection number of a tab: below the agents' numbers (`sw_mcp`), above the window's own.
const TAB_FIRST: u32 = 1 << 15;

/// Most tabs: one per open session.
pub(crate) const TABS_MAX: usize = SESSIONS_MAX;

/// One tab.
pub(crate) struct Tab {
    pub(crate) session: SessionId,
    pub(crate) connection: Connection,
    /// Its connection joined; until then nobody misses it.
    pub(crate) is_joined: bool,
}

/// The tabs, one per session, at most [TABS_MAX].
#[derive(Default)]
pub(crate) struct Tabs {
    pub(crate) held: Vec<Tab>,
}

impl Tabs {
    /// The first tab connection no tab holds.
    pub(crate) fn free(&self) -> Option<Connection> {
        (TAB_FIRST..)
            .take(TABS_MAX)
            .map(Connection)
            .find(|free| self.held.iter().all(|tab| tab.connection != *free))
    }

    /// The connection of the tab of session `id`.
    pub(crate) fn of(&self, id: SessionId) -> Option<Connection> {
        self.held.iter().find(|tab| tab.session == id).map(|tab| tab.connection)
    }

    /// Notes that the tab of session `id` joined on `connection`.
    pub(crate) fn joined(&mut self, id: SessionId, connection: Connection) {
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
    pub(crate) fn take(&mut self, id: SessionId) -> Option<Connection> {
        let at = self.held.iter().position(|tab| tab.session == id)?;
        Some(self.held.remove(at).connection)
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
