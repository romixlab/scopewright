//! One caller, for what goes on after its call (SCR-15).

use crate::{Actors, Arrival, Connection};

/// One caller on a connection. Work that outlasts a call keeps this, not the [Connection] alone: a later caller may get
/// that number, and is another one here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arrived {
    /// Its connection, for a call in its name once [Actors::is_here] says that it is still there.
    pub connection: Connection,
    arrival: Arrival,
}

impl Actors {
    /// The caller on `connection` now; `None` while nobody is on it.
    pub fn arrived(&self, connection: Connection) -> Option<Arrived> {
        let arrival = self.arrival(connection)?;
        Some(Arrived { connection, arrival })
    }

    /// Whether `caller` itself is still on its connection.
    pub fn is_here(&self, caller: Arrived) -> bool {
        self.arrival(caller.connection) == Some(caller.arrival)
    }
}
