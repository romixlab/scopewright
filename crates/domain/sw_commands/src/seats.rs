//! The tile each connection of an agent that runs in the app comes from (AI-27): the connection acts on that tile's
//! project, and what it opens goes beside that tile.
//!
//! When the project closes, its programs end and their connections leave before the session goes ([Process::end_seats]),
//! so no late call of theirs acts on the project that comes to the front.

use crate::Commands;
use crate::lock::locked;
use crate::process::Process;
use sw_actors::Connection;
use sw_agent::{Agents, Seat, TileId};
use sw_api_types::SessionId;
use wire_weaver::ConnectionId;

/// A connection of an agent in a tile.
struct Taken {
    connection: Connection,
    tile: TileId,
    /// The session of the tile's project.
    session: SessionId,
}

/// The connections of the agents in tiles, each with its tile: at most those the actors take.
#[derive(Default)]
pub(crate) struct Seats {
    taken: Vec<Taken>,
}

impl Seats {
    /// Notes that `connection` comes from the tile of `seat`.
    fn take(&mut self, connection: Connection, seat: &Seat) {
        self.leave(connection);
        self.taken.push(Taken { connection, tile: seat.tile, session: seat.session });
    }

    /// Forgets `connection`.
    fn leave(&mut self, connection: Connection) {
        self.taken.retain(|taken| taken.connection != connection);
    }

    /// The tile `connection` comes from; `None` for one of no tile.
    pub(crate) fn of(&self, connection: Connection) -> Option<TileId> {
        self.taken.iter().find(|taken| taken.connection == connection).map(|taken| taken.tile)
    }

    /// The session of the project of the tile `connection` comes from; `None` for one of no tile.
    fn session_of(&self, connection: Connection) -> Option<SessionId> {
        self.taken.iter().find(|taken| taken.connection == connection).map(|taken| taken.session)
    }

    /// The connections from the tiles of the project of `session`.
    fn of_project(&self, session: SessionId) -> Vec<Connection> {
        self.taken.iter().filter(|taken| taken.session == session).map(|taken| taken.connection).collect()
    }

    /// Forgets the connections that are not `connected` any more.
    pub(crate) fn follow(&mut self, connected: &[Connection]) {
        self.taken.retain(|taken| connected.contains(&taken.connection));
    }
}

/// Why a connection cannot act for a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatError {
    /// The project of the tile closed.
    Closed,
    /// The tile's program ended.
    Ended,
}

impl core::fmt::Display for SeatError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Closed => "the project of the agent's tile closed",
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

    /// Binds `connection`, on which an actor has joined, to the project of `seat`, and notes the tile it comes from.
    ///
    /// # Errors
    ///
    /// [SeatError::Closed] when that project closed meanwhile, [SeatError::Ended] when the tile's program ended.
    pub fn take_seat(&self, connection: ConnectionId, seat: &Seat) -> Result<(), SeatError> {
        let connection = Connection(connection.0);
        // Noted first and looked for last: a project that closes in between finds the connection, or its program is gone
        // from the table here.
        locked(&self.process.seats).take(connection, seat);
        let settled = self.process.with_sessions(|sessions| sessions.settle(connection, seat.session));
        let runs = |other: &Seat| (other.tile, other.session) == (seat.tile, seat.session);
        let taken = match settled {
            None => Err(SeatError::Closed),
            Some(()) if self.agents().seats().iter().any(runs) => {
                self.agents().joined(seat.tile);
                Ok(())
            }
            Some(()) => Err(SeatError::Ended),
        };
        if taken.is_err() {
            locked(&self.process.seats).leave(connection);
        }
        taken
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

    /// The session of the tile's project the caller on `connection` runs in; `None` for one of no tile.
    pub(crate) fn seated_in(&self, connection: Connection) -> Option<SessionId> {
        locked(&self.seats).session_of(connection)
    }

    /// Ends the programs in the tiles of the project of `session`, which closes: their tokens are refused from now on,
    /// and their connections leave at once. A call of theirs that waits for the person is withdrawn, and the gate
    /// refuses the next one. The session is still open then.
    pub(crate) fn end_seats(&self, session: SessionId) {
        self.agents.end_session(session);
        let leaving = locked(&self.seats).of_project(session);
        // The actors tell the process who left, which takes the seats' lock again.
        for connection in leaving {
            self.actors.leave(connection);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Seats;
    use sw_actors::Connection;
    use sw_agent::{Preset, Seat, TileId};
    use sw_api_types::SessionId;

    fn seat(tile: u64, session: u32) -> Seat {
        Seat {
            tile: TileId(tile),
            session: SessionId(session),
            name: "Claude".to_owned(),
            preset: Preset::Claude,
            host: None,
        }
    }

    #[test]
    fn a_connection_comes_from_one_tile_until_it_leaves() {
        let mut seats = Seats::default();
        seats.take(Connection(1), &seat(5, 1));
        seats.take(Connection(2), &seat(5, 1));
        seats.take(Connection(3), &seat(6, 2));
        assert_eq!((seats.of(Connection(2)), seats.of(Connection(3))), (Some(TileId(5)), Some(TileId(6))));
        assert_eq!(seats.of_project(SessionId(1)), [Connection(1), Connection(2)], "both of the closing project");
        seats.take(Connection(3), &seat(5, 1));
        assert_eq!(
            (seats.of(Connection(3)), seats.of_project(SessionId(2))),
            (Some(TileId(5)), vec![]),
            "the last tile counts"
        );
        seats.follow(&[Connection(2)]);
        assert_eq!((seats.of(Connection(1)), seats.of(Connection(2))), (None, Some(TileId(5))));
    }
}
