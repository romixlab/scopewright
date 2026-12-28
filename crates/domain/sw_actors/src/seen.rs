//! Whom a caller sees and stops: an agent on another PC and its scripts, only themselves (AI-32); everyone else, every
//! actor.

use crate::registry::Connection;
use crate::state::{Actors, State, is_far};
use sw_api_types::ActorId;

/// The actors a caller sees, with their grants and approvals, and may stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen(Option<Vec<ActorId>>);

impl Seen {
    /// Whether `actor` is one of them.
    pub fn has(&self, actor: ActorId) -> bool {
        self.0.as_ref().is_none_or(|own| own.contains(&actor))
    }
}

impl Actors {
    /// Whom the caller on `connection` sees and may stop.
    pub fn seen_by(&self, connection: Connection) -> Seen {
        by(&self.lock(), connection)
    }
}

/// Whom the caller on `connection` sees: every actor, or for an agent on another PC itself and what it started.
pub(crate) fn by(state: &State, connection: Connection) -> Seen {
    if !is_far(state, connection) {
        return Seen(None);
    }
    let Some(caller) = state.registry.on(connection) else {
        return Seen(Some(Vec::new()));
    };
    let agent = state.scripts.starter_of(caller.id).unwrap_or(caller.id);
    let mut own = state.scripts.started_by(agent);
    own.push(agent);
    Seen(Some(own))
}
