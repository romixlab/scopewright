//! Who makes a call.

use sw_actors::{Actors, Connection};
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind};
use sw_session_host::calls::connection;
use wire_weaver::CallContext;
use wire_weaver::call::Error;

/// Who makes an edit: an actor, as it was when it called.
#[derive(Clone, Debug)]
pub struct Who {
    /// The actor.
    pub id: ActorId,
    /// What it is.
    pub kind: ActorKind,
    /// The name its project keeps of it.
    pub name: String,
}

/// The actor that calls, with what it is, as `actors` knows it.
///
/// # Errors
///
/// When `actors` does not know the connection.
pub fn caller(actors: &Actors, cx: &CallContext) -> Result<ActorInfoOwned, Error> {
    actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))
}

/// Whether `connection` is one of the person's.
pub fn is_person(actors: &Actors, connection: Connection) -> bool {
    actors.me(connection).is_ok_and(|me| me.kind == ActorKind::Person)
}

/// Whether `actor` is a person; one that is not known any more counts as one.
pub fn is_a_person(actors: &Actors, actor: ActorId) -> bool {
    actors.get(actor).is_none_or(|info| info.kind == ActorKind::Person)
}
