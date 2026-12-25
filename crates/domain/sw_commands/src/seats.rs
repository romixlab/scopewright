//! The tile each connection of an agent that runs in the app comes from (AI-27): what it opens goes beside that tile,
//! and all connections of the tile work in one project ([crate::working]).

use crate::Commands;
use crate::process::Process;
use crate::working::Program;
use sw_actors::Connection;
use sw_agent::{Agents, Seat, TileId};
use sw_session_host::lock::locked;
use wire_weaver::ConnectionId;

/// A connection of an agent in a tile, or of a script it started.
#[derive(Clone, Copy)]
pub(crate) struct Taken {
    connection: Connection,
    tile: TileId,
}

/// The connections of the agents in tiles and of their scripts, each with its tile: at most those the actors take.
#[derive(Default)]
pub(crate) struct Seats {
    taken: Vec<Taken>,
}

impl Seats {
    /// Notes that `connection` comes from `tile`.
    fn take(&mut self, connection: Connection, tile: TileId) {
        self.leave(connection);
        self.taken.push(Taken { connection, tile });
    }

    /// The seat of `starter`, for a script it starts; `None` for one of no tile.
    pub(crate) fn seat_of(&self, starter: Connection) -> Option<Taken> {
        self.taken.iter().find(|taken| taken.connection == starter).copied()
    }

    /// Seats the script on `connection` in `seat`, its starter's, which it keeps when that one leaves; without one it sits in no tile, as its starter.
    pub(crate) fn take_as(&mut self, connection: Connection, seat: Option<Taken>) {
        self.leave(connection);
        self.taken.extend(seat.map(|seat| Taken { connection, ..seat }));
    }

    /// Forgets `connection`.
    fn leave(&mut self, connection: Connection) {
        self.taken.retain(|taken| taken.connection != connection);
    }

    /// The tile `connection` comes from; `None` for one of no tile.
    pub(crate) fn of(&self, connection: Connection) -> Option<TileId> {
        self.taken.iter().find(|taken| taken.connection == connection).map(|taken| taken.tile)
    }

    /// Forgets the connections that are not `connected` any more.
    pub(crate) fn follow(&mut self, connected: &[Connection]) {
        self.taken.retain(|taken| connected.contains(&taken.connection));
    }
}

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

#[cfg(test)]
mod tests {
    use super::Seats;
    use sw_actors::Connection;
    use sw_agent::TileId;

    #[test]
    fn a_connection_comes_from_one_tile_until_it_leaves() {
        let mut seats = Seats::default();
        for (connection, tile) in [(1, 5), (2, 5), (3, 6)] {
            seats.take(Connection(connection), TileId(tile));
        }
        assert_eq!((seats.of(Connection(2)), seats.of(Connection(3))), (Some(TileId(5)), Some(TileId(6))));
        seats.take(Connection(3), TileId(5));
        assert_eq!(seats.of(Connection(3)), Some(TileId(5)), "the last tile counts");
        seats.follow(&[Connection(2)]);
        assert_eq!((seats.of(Connection(1)), seats.of(Connection(2))), (None, Some(TileId(5))));
    }

    #[test]
    fn a_script_sits_where_its_starter_does_also_after_it_left() {
        let mut seats = Seats::default();
        seats.take(Connection(1), TileId(5));
        for (script, starter) in [(10, 1), (11, 2)] {
            let seat = seats.seat_of(Connection(starter));
            seats.take_as(Connection(script), seat);
        }
        assert_eq!((seats.of(Connection(10)), seats.of(Connection(11))), (Some(TileId(5)), None));
        seats.follow(&[Connection(10)]);
        assert_eq!(seats.of(Connection(10)), Some(TileId(5)));
    }
}
