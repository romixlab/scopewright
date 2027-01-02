//! A caller that asks its own questions (DEV-27): a connection of the person whose held calls wait for an answer
//! given where they were made. The device API view is one; every other caller of the person runs what the policy
//! would ask it about, since nobody would see the question.
//!
//! [Commands::asking] joins one to the caller's actor, a person's only, bound to the caller's session; the [Asking]
//! it gives holds it, and the connection leaves when it drops, its pending questions withdrawn.

use crate::commands::Commands;
use crate::window::ConnectionError;
use sw_actors::Connection;
use sw_api::Caller;
use sw_api_types::Effects;
use wire_weaver::ConnectionId;

/// The first connection number of an asking caller: above the windows' (`window`), below the tabs' (`tabs`).
const ASKING_FIRST: u32 = (1 << 14) + (1 << 13);

/// Most callers that ask their own questions at once: one per open device API view.
pub const ASKING_MAX: usize = 32;

/// Why an asking caller cannot be made.
pub type AskingError = ConnectionError;

/// A connection of the person that shows its held calls' questions itself; it leaves when this drops.
pub struct Asking {
    commands: Commands,
    connection: Connection,
}

impl Asking {
    /// The command API behind its gate as this caller.
    pub fn caller(&self) -> Caller {
        self.commands.caller()
    }

    /// Has the next calls go to the session that the window of `window` shows now; one that waits stays with its own.
    pub fn follow(&self, window: &Commands) {
        self.commands.process.with_sessions(|sessions| {
            let shown = sessions.id_of(window.caller);
            if sessions.id_of(self.connection) != shown {
                sessions.bind(self.connection, shown, false);
            }
        });
    }

    /// The connection.
    pub fn connection(&self) -> ConnectionId {
        ConnectionId(self.connection.0)
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.commands.process.actors.leave(self.connection);
    }
}

impl core::fmt::Debug for Asking {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Asking").field("connection", &self.connection.0).finish_non_exhaustive()
    }
}

impl Commands {
    /// A caller of this handle's person that asks its own questions, bound to the session this handle acts on.
    ///
    /// # Errors
    ///
    /// [ConnectionError::TooMany] past [ASKING_MAX], [ConnectionError::Join] when the caller is no person or is on as many
    /// connections as one actor takes.
    pub fn asking(&self) -> Result<Asking, AskingError> {
        self.asking_except(Effects::NONE)
    }

    /// As [Self::asking], but a call of which only `unasked` would ask runs at once (DEV-34).
    ///
    /// # Errors
    ///
    /// Those of [Self::asking].
    pub fn asking_except(&self, unasked: Effects) -> Result<Asking, AskingError> {
        let of = self.caller;
        let max = u32::try_from(ASKING_MAX).expect("the limit fits u32");
        let taken = self.process.actors.connections();
        let free = (ASKING_FIRST..ASKING_FIRST + max).map(Connection).find(|free| !taken.contains(free));
        let connection = free.ok_or(AskingError::TooMany { what: "views that ask their own questions", max: ASKING_MAX })?;
        self.process.actors.also_asking_on(of, connection, unasked).map_err(AskingError::Join)?;
        let session = self.process.with_sessions(|sessions| sessions.id_of(of));
        self.process.with_sessions(|sessions| sessions.bind(connection, session, false));
        let commands = self.on(ConnectionId(connection.0));
        Ok(Asking { commands, connection })
    }
}

#[cfg(test)]
mod tests {
    use super::{ASKING_FIRST, ASKING_MAX};

    #[test]
    fn asking_callers_lie_between_the_windows_and_the_tabs() {
        let last = ASKING_FIRST + u32::try_from(ASKING_MAX).expect("small");
        assert!(ASKING_FIRST >= (1 << 14) + 16, "above the windows");
        assert!(last <= 1 << 15, "the tabs start at 1 << 15");
    }
}
