//! The tile each connection of an agent that runs in the app comes from (AI-27): the connection acts on that tile's
//! project, and what it opens goes beside that tile.

use crate::Commands;
use crate::lock::locked;
use crate::process::Process;
use sw_actors::Connection;
use sw_agent::{Agents, Seat, TileId};
use wire_weaver::ConnectionId;

/// The connections of the agents in tiles, each with its tile: at most those the actors take.
#[derive(Default)]
pub(crate) struct Seats {
    taken: Vec<(Connection, TileId)>,
}

impl Seats {
    /// The tile `connection` comes from; `None` for one of no tile.
    pub(crate) fn of(&self, connection: Connection) -> Option<TileId> {
        self.taken.iter().find(|(taken, _)| *taken == connection).map(|(_, tile)| *tile)
    }

    /// Forgets the connections that are not `connected` any more.
    pub(crate) fn follow(&mut self, connected: &[Connection]) {
        self.taken.retain(|(connection, _)| connected.contains(connection));
    }
}

/// Why a connection cannot act for a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatError {
    /// The project of the tile closed.
    Closed,
}

impl core::fmt::Display for SeatError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("the project of the agent's tile closed")
    }
}

impl core::error::Error for SeatError {}

impl Commands {
    /// The programs that run in the app's tiles.
    pub fn agents(&self) -> &Agents {
        &self.process.agents
    }

    /// Binds `connection`, on which an actor has joined, to the project of `seat`, and notes the tile it comes from.
    ///
    /// # Errors
    ///
    /// [SeatError::Closed] when that project closed meanwhile.
    pub fn take_seat(&self, connection: ConnectionId, seat: &Seat) -> Result<(), SeatError> {
        let connection = Connection(connection.0);
        self.process
            .with_sessions(|sessions| sessions.bind(connection, seat.session, false))
            .ok_or(SeatError::Closed)?;
        locked(&self.process.seats).taken.push((connection, seat.tile));
        Ok(())
    }

    /// The tile the caller on `connection` runs in; `None` for one of no tile.
    pub fn tile_of(&self, connection: ConnectionId) -> Option<TileId> {
        self.process.tile_of(Connection(connection.0))
    }
}

impl Process {
    /// The tile the caller on `connection` runs in.
    pub(crate) fn tile_of(&self, connection: Connection) -> Option<TileId> {
        locked(&self.seats).of(connection)
    }
}
