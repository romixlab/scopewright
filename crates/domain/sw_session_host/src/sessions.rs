//! The sessions open in the process (PLAT-8): one per open project, at most the caller's `max`, and the session each
//! connection is bound to.
//!
//! A connection acts on the session it is bound to. A connection that arrives binds to the focused session: the one
//! the person last attached to, made or opened. A session's id is never given twice.
//!
//! The connection of an agent in a tile has a home: the session of the tile's project (AI-27). When it went to another
//! session and that one closes, it goes back home, not to the session the person happens to look at.

use std::collections::BTreeMap;
use std::sync::Arc;
use sw_actors::Connection;
use sw_api_types::SessionId;

/// No room for one more session: as many as the caller's `max` are open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

/// The open sessions of type `S`, and the session each connection is bound to.
pub struct Sessions<S> {
    /// Oldest first; never empty.
    open: Vec<(SessionId, Arc<S>)>,
    bound: BTreeMap<Connection, SessionId>,
    /// The session of the project each connection of a tile's agent belongs to.
    homes: BTreeMap<Connection, SessionId>,
    focused: SessionId,
    /// The last id given.
    last: u32,
}

impl<S> Sessions<S> {
    /// The sessions of a process that starts with `first`, focused, as session 1.
    pub fn new(first: Arc<S>) -> Self {
        let id = SessionId(1);
        Self {
            open: vec![(id, first)],
            bound: BTreeMap::new(),
            homes: BTreeMap::new(),
            focused: id,
            last: id.0,
        }
    }

    /// An id for a session about to open, refused past `max` open already; the id is spent even when the session
    /// never opens.
    pub fn reserve(&mut self, max: usize) -> Result<SessionId, Full> {
        if self.open.len() >= max {
            return Err(Full);
        }
        self.last += 1;
        Ok(SessionId(self.last))
    }

    /// Adds `session` under the id [Self::reserve] gave, refused past `max` open already.
    pub fn add(&mut self, id: SessionId, session: Arc<S>, max: usize) -> Result<(), Full> {
        assert!(id.0 <= self.last, "a session opens under an id reserve gave");
        if self.open.len() >= max {
            return Err(Full);
        }
        self.open.push((id, session));
        Ok(())
    }

    /// The session `connection` acts on: the one it is bound to, else the focused one.
    pub fn of(&self, connection: Connection) -> &Arc<S> {
        let id = self.bound.get(&connection).copied().unwrap_or(self.focused);
        self.get(id).expect("a bound or focused session is open")
    }

    /// The id of the session `connection` acts on.
    pub fn id_of(&self, connection: Connection) -> SessionId {
        self.bound.get(&connection).copied().unwrap_or(self.focused)
    }

    pub fn get(&self, id: SessionId) -> Option<&Arc<S>> {
        self.open.iter().find(|(open, _)| *open == id).map(|(_, session)| session)
    }

    pub fn focused(&self) -> &Arc<S> {
        self.get(self.focused).expect("the focused session is open")
    }

    pub fn focused_id(&self) -> SessionId {
        self.focused
    }

    /// The open sessions, oldest first.
    pub fn all(&self) -> Vec<(SessionId, Arc<S>)> {
        self.open.clone()
    }

    /// Binds `connection` to session `id`, which the person's connection also focuses; `None` for a session not open.
    pub fn bind(&mut self, connection: Connection, id: SessionId, person: bool) -> Option<()> {
        self.get(id)?;
        self.bound.insert(connection, id);
        if person {
            self.focused = id;
        }
        Some(())
    }

    /// Binds `connection` to session `id` and makes that its home; `None` for a session not open.
    pub fn settle(&mut self, connection: Connection, id: SessionId) -> Option<()> {
        self.bind(connection, id, false)?;
        self.homes.insert(connection, id);
        Some(())
    }

    /// Follows the connections the actors are on: one that arrived binds to the focused session, one that left
    /// is unbound.
    pub fn follow(&mut self, connected: &[Connection]) {
        self.bound.retain(|connection, _| connected.contains(connection));
        self.homes.retain(|connection, _| connected.contains(connection));
        for connection in connected {
            self.bound.entry(*connection).or_insert(self.focused);
        }
    }

    /// Whether session `id` is open, not focused, and no connection that `keeps` holds is bound to it.
    pub fn unused(&self, id: SessionId, keeps: impl Fn(Connection) -> bool) -> bool {
        self.get(id).is_some() && id != self.focused && !self.bound.iter().any(|(connection, bound)| *bound == id && keeps(*connection))
    }

    /// Whether session `id` is the only one open.
    pub fn alone(&self, id: SessionId) -> bool {
        matches!(self.open.as_slice(), [(only, _)] if *only == id)
    }

    /// Takes session `id` out, unless it is the last. The focus moves to the newest of the others when it was on it,
    /// and the connections bound to it move to their home, else to the focused session.
    pub fn remove(&mut self, id: SessionId) -> Option<Arc<S>> {
        if self.open.len() < 2 {
            return None;
        }
        let at = self.open.iter().position(|(open, _)| *open == id)?;
        let (_, removed) = self.open.remove(at);
        if self.focused == id {
            self.focused = self.open.last().expect("another session is open").0;
        }
        self.homes.retain(|_, home| *home != id);
        for (connection, bound) in self.bound.iter_mut().filter(|(_, bound)| **bound == id) {
            *bound = self.homes.get(connection).copied().unwrap_or(self.focused);
        }
        Some(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::{Full, Sessions};
    use std::sync::Arc;
    use sw_actors::Connection;
    use sw_api_types::SessionId;
    use sw_session_api::SESSIONS_MAX;

    const AGENT: Connection = Connection(7);

    fn two() -> Sessions<&'static str> {
        let mut sessions = Sessions::new(Arc::new("a"));
        let b = sessions.reserve(SESSIONS_MAX).expect("room");
        sessions.add(b, Arc::new("b"), SESSIONS_MAX).expect("room");
        sessions.follow(&[Connection::LOCAL, AGENT]);
        sessions
    }

    #[test]
    fn a_connection_acts_on_its_session_and_an_arriving_one_on_the_focused() {
        let mut sessions = two();
        assert_eq!(**sessions.of(AGENT), "a", "bound to the focused session on arrival");
        sessions.bind(AGENT, SessionId(2), false).expect("open");
        assert_eq!(**sessions.of(AGENT), "b");
        assert_eq!(**sessions.of(Connection::LOCAL), "a", "an agent moves no focus");
        sessions.bind(Connection::LOCAL, SessionId(2), true).expect("open");
        sessions.follow(&[Connection::LOCAL, AGENT, Connection(8)]);
        assert_eq!(sessions.id_of(Connection(8)), SessionId(2), "the person moved the focus");
        assert_eq!(sessions.bind(AGENT, SessionId(9), false), None);
    }

    #[test]
    fn ids_are_never_given_twice_and_the_count_is_bounded() {
        let mut sessions = two();
        let removed = sessions.remove(SessionId(2));
        assert!(removed.is_some());
        assert_eq!(sessions.reserve(SESSIONS_MAX), Ok(SessionId(3)));
        for _ in 1..SESSIONS_MAX {
            let id = sessions.reserve(SESSIONS_MAX).expect("room");
            sessions.add(id, Arc::new("more"), SESSIONS_MAX).expect("room");
        }
        assert_eq!(sessions.reserve(SESSIONS_MAX), Err(Full));
    }

    #[test]
    fn the_count_is_bounded_by_the_callers_own_max() {
        let mut sessions = two();
        assert_eq!(sessions.reserve(2), Err(Full), "two are open already");
        sessions.remove(SessionId(2));
        let id = sessions.reserve(2).expect("room for a second");
        sessions.add(id, Arc::new("b"), 2).expect("room for a second");
        assert_eq!(sessions.reserve(2), Err(Full));
    }

    #[test]
    fn a_removed_session_hands_its_connections_and_focus_on() {
        let mut sessions = two();
        sessions.bind(Connection::LOCAL, SessionId(2), true).expect("open");
        sessions.bind(AGENT, SessionId(2), false).expect("open");
        assert!(!sessions.unused(SessionId(2), |_| true));
        assert!(sessions.unused(SessionId(1), |_| true), "nobody is on the first");
        sessions.remove(SessionId(2)).expect("not the last");
        assert_eq!(sessions.focused_id(), SessionId(1));
        assert_eq!(sessions.id_of(AGENT), SessionId(1));
        assert!(sessions.alone(SessionId(1)));
        assert!(sessions.remove(SessionId(1)).is_none(), "the last session stays");
    }

    #[test]
    fn an_agent_of_a_tile_goes_back_to_its_project() {
        let mut sessions = two();
        let c = sessions.reserve(SESSIONS_MAX).expect("room");
        sessions.add(c, Arc::new("c"), SESSIONS_MAX).expect("room");
        sessions.settle(AGENT, SessionId(2)).expect("open");
        assert_eq!(sessions.id_of(AGENT), SessionId(2), "its tile's project, though another is in front");
        assert_eq!(sessions.focused_id(), SessionId(1), "it moves no focus");
        sessions.bind(AGENT, c, false).expect("open");
        sessions.remove(c).expect("not the last");
        assert_eq!(sessions.id_of(AGENT), SessionId(2), "home, not to the project in front");
        assert_eq!(sessions.settle(AGENT, c), None, "a closed project is no home");

        sessions.follow(&[Connection::LOCAL]);
        sessions.follow(&[Connection::LOCAL, AGENT]);
        assert_eq!(sessions.id_of(AGENT), SessionId(1), "a departed connection has no home");
    }

    #[test]
    fn a_departed_connection_is_unbound() {
        let mut sessions = two();
        sessions.bind(AGENT, SessionId(2), false).expect("open");
        assert!(!sessions.unused(SessionId(2), |_| true));
        assert!(sessions.unused(SessionId(2), |connection| connection != AGENT), "the agent is not kept");
        sessions.follow(&[Connection::LOCAL]);
        assert!(sessions.unused(SessionId(2), |_| true));
    }
}
