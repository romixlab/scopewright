//! The tile each connection of an agent that runs in the app comes from (AI-27): what it opens goes beside that tile,
//! and all connections of the tile work in one project ([crate::working]).

use crate::commands::Commands;
use crate::process::Process;
use crate::process::works::Program;
use sw_actors::Connection;
use sw_agent::{Agents, Seat, TileId};
use sw_session_host::lock::locked;
use wire_weaver::ConnectionId;

/// Why a connection cannot act for a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatError {
    /// The tile's program ended.
    Ended,
}

impl core::fmt::Display for SeatError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Ended => "the program of the agent's tile ended",
        })
    }
}

impl core::error::Error for SeatError {}

impl Commands {
    /// The programs that run in the app's tiles.
    pub fn agents(&self) -> &Agents {
        &self.process.agents
    }

    /// Notes that `connection`, on which an actor has joined, comes from the tile of `seat`: it works in the project of
    /// the tile's program.
    ///
    /// # Errors
    ///
    /// [SeatError::Ended] when the tile's program ended.
    pub fn take_seat(&self, connection: ConnectionId, seat: &Seat) -> Result<(), SeatError> {
        let connection = Connection(connection.0);
        // Noted first and looked for last: a program that ends in between is gone from the table here.
        locked(&self.process.seats).take(connection, seat.tile);
        let at = self.process.open_project(seat.session).map(|(key, _)| key);
        locked(&self.process.works).join(connection, Program::Tile(seat.tile), at.into());
        let runs = |other: &Seat| (other.tile, other.session) == (seat.tile, seat.session);
        if self.agents().seats().iter().any(runs) {
            self.agents().joined(seat.tile);
            Ok(())
        } else {
            locked(&self.process.seats).leave(connection);
            Err(SeatError::Ended)
        }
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
