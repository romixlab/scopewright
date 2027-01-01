//! Which connection comes from which tile (AI-27): see [crate::seats].

use sw_actors::Connection;
use sw_agent::TileId;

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
    pub(crate) fn take(&mut self, connection: Connection, tile: TileId) {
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
    pub(crate) fn leave(&mut self, connection: Connection) {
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
