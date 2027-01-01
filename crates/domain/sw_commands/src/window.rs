//! The app's windows as callers (PLAT-8): each OS window is a connection of the person, bound to the session it
//! shows, so two windows show two sessions at once.
//!
//! [Commands::on] names the connection a handle's calls come on and whose session its reads of track data take;
//! [Commands::caller] is the command API as that caller. [Commands::window] joins a new connection to the caller's
//! actor; the [Window] it gives holds it, and the connection leaves when the window drops.

use crate::commands::Commands;
use crate::state::Session;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_actors::{Connection, JoinError, ProjectKey};
use sw_api::Caller;
use sw_api_types::{RunId, SessionId};
use sw_capture::Captures;
use sw_session_api::{SESSIONS_MAX, SessionInfoOwned};
use wire_weaver::ConnectionId;

/// The first connection number of a window: above the main window's own, below the tabs' (`tabs`).
const WINDOW_FIRST: u32 = 1 << 14;

/// Most windows beside the main one: one per open session.
pub const WINDOWS_MAX: usize = SESSIONS_MAX;

/// Why a further connection of the caller's actor cannot be made: a window, or a caller that asks its own questions
/// ([crate::Asking]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionError {
    /// `max` of them, `what`, are open: "windows".
    TooMany { what: &'static str, max: usize },
    /// The caller's connection does not take one more, or is not a person's where one must be.
    Join(JoinError),
}

/// Why a window cannot open.
pub type WindowError = ConnectionError;

impl core::fmt::Display for ConnectionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TooMany { what, max } => write!(f, "{max} {what} are open"),
            Self::Join(error) => write!(f, "the connection does not join: {error}"),
        }
    }
}

impl core::error::Error for ConnectionError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::TooMany { .. } => None,
            Self::Join(error) => Some(error),
        }
    }
}

/// An OS window of the app: a connection of the person, which leaves when this drops.
pub struct Window {
    commands: Commands,
    connection: Connection,
}

impl Window {
    /// The commands as this window's caller.
    pub fn commands(&self) -> &Commands {
        &self.commands
    }

    /// The window's connection.
    pub fn connection(&self) -> ConnectionId {
        ConnectionId(self.connection.0)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.commands.process.actors.leave(self.connection);
    }
}

impl core::fmt::Debug for Window {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Window").field("connection", &self.connection.0).finish_non_exhaustive()
    }
}

impl Commands {
    /// These commands as the caller on `connection`: [Self::caller] calls on it, and the reads of track data
    /// ([Self::captures], [Self::stores] and the like) take the session it is bound to.
    #[must_use]
    pub fn on(&self, connection: ConnectionId) -> Self {
        Self {
            process: self.process.clone(),
            caller: Connection(connection.0),
            project: None,
        }
    }

    /// These commands as the caller on `connection`, whose reads of track data take `project`, whatever its window shows;
    /// `None` once that closed.
    #[must_use]
    pub fn of_project(&self, connection: ConnectionId, project: ProjectKey) -> Option<Self> {
        self.process.project(project)?;
        Some(Self { project: Some(project), ..self.on(connection) })
    }

    /// These commands with their reads kept to the project they show now, whatever their window shows later: for what is asked in
    /// a window and drawn after.
    #[must_use]
    pub fn kept_to_project(&self) -> Self {
        Self { project: Some(self.shown().key()), ..self.clone() }
    }

    /// The command API behind its gate as this handle's caller: on its connection ([Self::on]), at first
    /// `ConnectionId::LOCAL`, the main window's.
    pub fn caller(&self) -> Caller {
        Caller::new(Arc::new(self.clone().served()), ConnectionId(self.caller.0))
    }

    /// Opens a window: a new connection of this caller's actor, at first bound to the focused session. Its first
    /// call is usually `session.attach` to the session it shows.
    ///
    /// # Errors
    ///
    /// [WindowError::TooMany] past [WINDOWS_MAX] windows, [WindowError::Join] when the caller is no actor or is on
    /// as many connections as one actor takes.
    pub fn window(&self) -> Result<Window, WindowError> {
        let of = self.caller;
        let max = u32::try_from(WINDOWS_MAX).expect("the limit fits u32");
        let taken = self.process.actors.connections();
        let free = (WINDOW_FIRST..WINDOW_FIRST + max).map(Connection).find(|free| !taken.contains(free));
        let connection = free.ok_or(WindowError::TooMany { what: "windows", max: WINDOWS_MAX })?;
        self.process.actors.also_on(of, connection).map_err(WindowError::Join)?;
        Ok(Window { commands: self.on(ConnectionId(connection.0)), connection })
    }

    /// The session this handle's caller acts on.
    pub(crate) fn shown(&self) -> Arc<Session> {
        let own = self.project.and_then(|key| self.process.project(key));
        own.unwrap_or_else(|| self.process.window_session(self.caller))
    }

    /// The project a view of `run`'s tracks reads: session `own` while its store holds the run, else the session this
    /// handle's caller shows when its store does, else the oldest open session whose store does. `None` when no open
    /// session holds it, such as after its project closed. Another project brought to the front leaves a view on its
    /// own.
    pub fn holding(&self, run: RunId, own: Option<SessionId>) -> Option<Holding> {
        let shown = self.shown();
        let mut sessions = self.process.sessions();
        sessions.sort_by_key(|session| (Some(session.id) != own, session.id != shown.id));
        sessions.into_iter().find_map(|session| {
            let captures = session.tapes().captures().clone();
            captures.store().run_record(run).is_ok().then_some(Holding { session: session.id, captures })
        })
    }
}

impl Commands {
    /// The store session `id` keeps its tapes in now; `None` once it closed. The only session's close leaves it open on
    /// a new, untitled project in another store.
    pub fn captures_of(&self, id: SessionId) -> Option<Captures> {
        let session = self.process.with_sessions(|sessions| sessions.get(id).cloned())?;
        let captures = session.tapes().captures().clone();
        Some(captures)
    }

    /// Session `id` as `session.list` shows it, such as its name and colour for the band on its tiles' heads;
    /// `None` once it closed.
    pub fn session_info(&self, id: SessionId) -> Option<SessionInfoOwned> {
        self.process.with_sessions(|sessions| sessions.get(id).cloned()).map(|session| session.info())
    }

    /// Whether session `id` shows the demo project (PLAT-60): from before its opening moves the focus there until that
    /// project closes.
    pub fn is_demo(&self, id: SessionId) -> bool {
        self.process
            .with_sessions(|sessions| sessions.get(id).is_some_and(|session| session.is_demo.load(Ordering::Acquire)))
    }
}

/// The session whose store holds a run, and that store: what a view bound to the run's tracks reads.
#[derive(Clone)]
pub struct Holding {
    /// The session: the view's project.
    pub session: SessionId,
    /// Its store, where the view reads the run.
    pub captures: Captures,
}

impl Holding {
    /// Whether the project closed: its session is gone, or goes on with another project in another store.
    pub fn has_closed(&self, commands: &Commands) -> bool {
        let now = commands.captures_of(self.session);
        now.is_none_or(|now| !Arc::ptr_eq(self.captures.store(), now.store()))
    }
}

impl core::fmt::Debug for Holding {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Holding").field("session", &self.session).finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::{WINDOW_FIRST, WINDOWS_MAX};

    #[test]
    fn windows_lie_below_the_tabs() {
        let last = WINDOW_FIRST + u32::try_from(WINDOWS_MAX).expect("small");
        assert!(last <= 1 << 15, "the tabs start at 1 << 15");
    }
}
