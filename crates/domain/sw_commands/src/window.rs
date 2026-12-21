//! The app's windows as callers (PLAT-8): each OS window is a connection of the person, bound to the session it
//! shows, so two windows show two sessions at once.
//!
//! [Commands::on] names the connection a handle's calls come on and whose session its reads of track data take;
//! [Commands::caller] is the command API as that caller. [Commands::window] joins a new connection to the caller's
//! actor; the [Window] it gives holds it, and the connection leaves when the window drops.

use crate::Commands;
use crate::state::Session;
use std::sync::Arc;
use sw_actors::{Connection, JoinError};
use sw_api::Caller;
use sw_session_api::SESSIONS_MAX;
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
        Self { process: self.process.clone(), caller: Connection(connection.0) }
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
        self.process.session_of(self.caller)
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
