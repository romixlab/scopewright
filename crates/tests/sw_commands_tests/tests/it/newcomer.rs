//! A caller that leaves, and the next one on its connection: what the first began never goes on for the second.

use crate::{AGENT, Bench};
use sw_actors::Joining;
use sw_api_types::{ActorKind, Face};

/// The agent leaves, and another one joins on its connection.
pub(crate) fn replaces_the_agent(bench: &Bench) {
    let actors = bench.commands.actors();
    actors.leave(AGENT);
    let newcomer = Joining {
        name: "other",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    actors.join(AGENT, &newcomer, bench.commands.now()).expect("the number is free");
}
