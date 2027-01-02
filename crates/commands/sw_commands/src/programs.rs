//! The programs outside the app that call its commands over a socket (AI-1, SCR-3): each joins the actors on a connection
//! of its own and leaves with it, whatever protocol it speaks.

use crate::commands::Commands;
use crate::seats::SeatError;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use sw_actors::{Actors, Connection, JoinError, Joining, Tile, clipped};
use sw_agent::Seat;
use sw_api_types::{ACTOR_NAME_MAX, ActorId, ActorKind, CLIENT_MAX, Face};
use wire_weaver::{CallContext, ConnectionId, SpanId, TraceContext, TraceFlags, TraceId};

/// The first connection number a program gets; those below are the host's.
const CONNECTION_FIRST: u32 = 1 << 16;

/// Most connection numbers a program tries before it gives up joining.
const JOIN_TRIES_MAX: u32 = 8;

/// Room left in an actor's name for the `#N` the actors add.
const NAME_NUMBER_ROOM: usize = 8;

/// Joins programs to the actors of the app. Its clones number connections together, so the hosts of one app share one.
#[derive(Clone)]
pub struct Programs {
    commands: Commands,
    next_connection: Arc<AtomicU32>,
}

/// A program that wants to call commands, as it says about itself: nothing here decides what it may do.
#[derive(Debug, Clone, Copy)]
pub struct Newcomer<'a> {
    /// Its name; the actors add a number to it.
    pub name: &'a str,
    /// The name of one that gives none.
    pub unnamed: &'a str,
    /// Its name and version, for the list of actors.
    pub client: &'a str,
    /// How it reaches the app.
    pub face: Face,
    /// Ends the trace ids of its calls, so those of two faces differ.
    pub trace_tag: [u8; 4],
}

/// Why a program could not join.
#[derive(Debug)]
pub enum ProgramError {
    /// The actors did not take it.
    Join(JoinError),
    /// It cannot act for its tile.
    Seat(SeatError),
}

impl core::fmt::Display for ProgramError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Join(error) => write!(f, "could not join the session: {error}"),
            Self::Seat(error) => write!(f, "could not join the session: {error}"),
        }
    }
}

impl core::error::Error for ProgramError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Join(error) => Some(error),
            Self::Seat(error) => Some(error),
        }
    }
}

impl Programs {
    /// The programs that call `commands`.
    pub fn new(commands: &Commands) -> Self {
        Self {
            commands: commands.clone(),
            next_connection: Arc::new(AtomicU32::new(CONNECTION_FIRST)),
        }
    }

    /// The commands they call.
    pub fn commands(&self) -> &Commands {
        &self.commands
    }

    /// Joins `newcomer` on a fresh connection as an agent, never as a person: under the name of its tile when it runs in the one of `seat`, else under its own with a number.
    ///
    /// # Errors
    ///
    /// When the actors take no more, or the tile's program ended meanwhile.
    pub fn join(&self, newcomer: &Newcomer<'_>, seat: Option<&Seat>) -> Result<Joined, ProgramError> {
        let name = clipped(&printable(newcomer.name), ACTOR_NAME_MAX - NAME_NUMBER_ROOM);
        let name = if name.is_empty() { newcomer.unnamed.to_owned() } else { name };
        let client = clipped(&printable(newcomer.client), CLIENT_MAX);
        let joining = Joining {
            name: seat.map_or(&name, |seat| &seat.name),
            kind: ActorKind::Agent,
            face: newcomer.face,
            client: Some(&client),
        };
        let mut last = JoinError::ConnectionInUse;
        for _try in 0..JOIN_TRIES_MAX {
            let connection = Connection(self.next_connection.fetch_add(1, Ordering::Relaxed));
            match self.enter(connection, &joining, seat) {
                Ok(actor) => {
                    // it leaves again when its seat is refused
                    let joined = Joined {
                        actors: self.commands.actors().clone(),
                        connection,
                        actor,
                        calls: AtomicU64::new(0),
                        trace_tag: newcomer.trace_tag,
                    };
                    if let Some(seat) = seat {
                        self.commands.take_seat(joined.connection_id(), seat).map_err(ProgramError::Seat)?;
                    }
                    return Ok(joined);
                }
                Err(JoinError::ConnectionInUse) => last = JoinError::ConnectionInUse,
                Err(error) => return Err(ProgramError::Join(error)),
            }
        }
        Err(ProgramError::Join(last))
    }

    /// Joins the actors on `connection`, under the tile's name as given or `joining`'s with a number.
    fn enter(&self, connection: Connection, joining: &Joining<'_>, seat: Option<&Seat>) -> Result<ActorId, JoinError> {
        let (actors, now) = (self.commands.actors(), self.commands.clock().now());
        match seat {
            Some(seat) => {
                let tile = match &seat.host {
                    Some(pc) => Tile::far(seat.tile.0, &pc.address),
                    None => Tile::here(seat.tile.0),
                };
                // the app started this program itself; a command the person typed may be any
                let tile = match seat.own_program() {
                    Some(program) => tile.running(program),
                    None => tile,
                };
                actors.join_named(connection, (joining, tile), now)
            }
            None => actors.join(connection, joining, now),
        }
    }
}

/// A program among the actors. It leaves when this is dropped, and the approvals it waits for are withdrawn.
pub struct Joined {
    actors: Arc<Actors>,
    connection: Connection,
    actor: ActorId,
    /// Calls made so far, which number each call's trace.
    calls: AtomicU64,
    trace_tag: [u8; 4],
}

impl Joined {
    /// The connection its calls come on.
    pub const fn connection(&self) -> Connection {
        self.connection
    }

    /// [Self::connection] as a call's context names it.
    pub const fn connection_id(&self) -> ConnectionId {
        ConnectionId(self.connection.0)
    }

    /// Who it is.
    pub const fn actor(&self) -> ActorId {
        self.actor
    }

    /// Leaves the actors now; once more does nothing.
    pub fn leave(&self) {
        self.actors.leave(self.connection);
    }

    /// A context for one call: the program's connection and a fresh trace, which the gate keys the call's approval by.
    pub fn context(&self) -> CallContext {
        let mut cx = CallContext::local().with_connection(self.connection_id());
        cx.trace = Some(self.next_trace());
        cx
    }

    /// The trace of the next call, which no other call of the app has.
    pub fn next_trace(&self) -> TraceContext {
        let call = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
        let mut trace_id = [0; 16];
        trace_id[..4].copy_from_slice(&self.connection.0.to_le_bytes());
        trace_id[4..12].copy_from_slice(&call.to_le_bytes());
        trace_id[12..].copy_from_slice(&self.trace_tag);
        TraceContext {
            trace_id: TraceId(trace_id),
            parent_id: SpanId(call.to_le_bytes()),
            flags: TraceFlags::SAMPLED,
        }
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        self.leave();
    }
}

impl core::fmt::Debug for Joined {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Joined")
            .field("connection", &self.connection.0)
            .field("actor", &self.actor)
            .finish_non_exhaustive()
    }
}

/// `text` without control characters, so a program's name cannot fake lines in a panel.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::printable;

    #[test]
    fn a_name_fakes_no_lines() {
        assert_eq!(printable("a\nb\u{1b}[2J\tc"), "ab[2Jc");
    }
}
