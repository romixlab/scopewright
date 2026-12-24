//! Scripts (SCR-1): a run is an actor of its own, of kind tool, whose calls are ruled by the rights of whoever started
//! it.
//!
//! An agent's script has the agent's rules and grants, and stops with it: once the agent is stopped or gone, what was
//! granted to its script ends too, and the script may only read. A person's script does what the person may
//! do from a panel, without a question for the commands the person saw listed ([Trust]). No script ever makes a
//! permanent change.

use crate::policy::{self, Decided, Device};
use crate::registry::{Connection, JoinError, Joining, Registry};
use crate::{Actors, State};
use sw_actors_api::ACTORS_MAX;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind, Decision, Effects, Face, SessionTime};

/// Most paths [Trust::Listed] holds; a script that lists more asks for the rest.
pub const LISTED_MAX: usize = 256;

/// What a person's script may do without a question. An agent's script never has more than the agent, so it says
/// nothing there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trust {
    /// Every command.
    Every,
    /// The commands at these paths, which the person saw; a risky one at another path asks. `[*]` stands for any index.
    /// Those on a role hold for the device it had then: once it gets another, they ask too.
    Listed(Vec<String>),
    /// The commands an agent may call without a question; the others ask, each time.
    Asks,
}

/// A run that goes on, and on whose behalf.
struct Behalf {
    script: ActorId,
    of: ActorId,
    trust: Trust,
    /// The roles that got another device since it started.
    moved: Vec<String>,
    /// Whoever started it is an agent on another PC.
    is_far: bool,
    /// The agent or tool that started it left, for good: one that joins under its name later is another.
    is_left: bool,
}

/// The scripts that run.
#[derive(Default)]
pub(crate) struct Scripts {
    running: Vec<Behalf>,
}

/// How the policy rules a script's call.
pub(crate) struct Ruled {
    /// The decision, permanent changes refused.
    pub(crate) decided: Decided,
    /// Whose grants cover it besides the script's own.
    pub(crate) of: ActorId,
    /// Whoever started it is stopped, or is an agent that left.
    pub(crate) stopped: bool,
}

impl Scripts {
    /// Forgets the run `script`, which left.
    pub(crate) fn ended(&mut self, script: ActorId) {
        self.running.retain(|behalf| behalf.script != script);
    }

    /// Notes that `of`, an agent or a tool, left: the runs it started may do no more.
    pub(crate) fn left(&mut self, of: ActorId) {
        for behalf in self.running.iter_mut().filter(|behalf| behalf.of == of) {
            behalf.is_left = true;
        }
    }

    /// The runs that `of` started.
    pub(crate) fn started_by(&self, of: ActorId) -> Vec<ActorId> {
        self.running.iter().filter(|behalf| behalf.of == of).map(|behalf| behalf.script).collect()
    }

    /// Whoever started `script`; `None` for no script.
    pub(crate) fn starter_of(&self, script: ActorId) -> Option<ActorId> {
        self.of(script).map(|behalf| behalf.of)
    }

    /// Notes that `role` has another device now, or none: what a person saw listed for it holds no more.
    pub(crate) fn role_moved(&mut self, role: &str) {
        for behalf in &mut self.running {
            if !behalf.moved.iter().any(|known| known == role) {
                behalf.moved.push(role.to_owned());
            }
        }
    }

    /// Whether `script` runs for an agent on another PC.
    pub(crate) fn is_far(&self, script: ActorId) -> bool {
        self.of(script).is_some_and(|behalf| behalf.is_far)
    }

    fn of(&self, script: ActorId) -> Option<&Behalf> {
        self.running.iter().find(|behalf| behalf.script == script)
    }
}

/// How `state` rules a call of `actor` with `effects` at `path` of `device`; `None` when `actor` is no script.
pub(crate) fn ruled(state: &State, actor: &ActorInfoOwned, (device, path): (Device<'_>, &str), effects: Effects) -> Option<Ruled> {
    let behalf = state.scripts.of(actor.id)?;
    let refused = Decided { decision: Decision::Refuse, asked: Effects::NONE };
    let Some(starter) = state.registry.get(behalf.of) else {
        return Some(Ruled { decided: refused, of: behalf.of, stopped: true });
    };
    let decided = if effects.contains(Effects::PERMANENT) {
        refused
    } else if starter.kind == ActorKind::Person {
        let own = policy::decide(&state.rules, starter, device, effects);
        match own.decision {
            Decision::Allow | Decision::Ask if behalf.covers(device, path) => Decided { decision: Decision::Allow, asked: Effects::NONE },
            Decision::Allow | Decision::Ask => policy::decide(&state.rules, actor, device, effects),
            Decision::Refuse | Decision::Unknown(_) => own,
        }
    } else {
        policy::decide(&state.rules, starter, device, effects)
    };
    Some(Ruled {
        decided,
        of: behalf.of,
        stopped: starter.stopped || behalf.is_left,
    })
}

impl Behalf {
    /// Whether a call at `path` of `device` needs no question.
    fn covers(&self, device: Device<'_>, path: &str) -> bool {
        match &self.trust {
            Trust::Every => true,
            Trust::Listed(paths) => {
                let moved = matches!(device, Device::Role { name, .. } if self.moved.iter().any(|role| role == name));
                !moved && paths.iter().any(|listed| same_path(listed, path))
            }
            Trust::Asks => false,
        }
    }
}

/// Whether `path` is the one `listed` names, whose `[*]` stands for any index.
fn same_path(listed: &str, path: &str) -> bool {
    let mut parts = listed.split("[*]");
    let Some(mut rest) = parts.next().and_then(|first| path.strip_prefix(first)) else {
        return false;
    };
    for part in parts {
        let Some((index, after)) = rest.strip_prefix('[').and_then(|rest| rest.split_once(']')) else {
            return false;
        };
        if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        let Some(after) = after.strip_prefix(part) else { return false };
        rest = after;
    }
    rest.is_empty()
}

impl Actors {
    /// Binds a run of the script `name`, started by the actor on `of`, to `connection` as an actor of its own. It is a
    /// script until [Self::leave].
    ///
    /// # Errors
    ///
    /// Those of [Self::join], [JoinError::NoActor] when nobody is on `of`, and [JoinError::IsAScript] when a script is:
    /// none starts another.
    pub fn join_script(
        &self,
        connection: Connection,
        of: Connection,
        (name, trust): (&str, Trust),
        now: SessionTime,
    ) -> Result<ActorId, JoinError> {
        let joining = Joining { name, kind: ActorKind::Tool, face: Face::Script, client: None };
        let max = self.settings.connected_max.min(ACTORS_MAX);
        self.change(|state| {
            let is_far = state.registry.is_far(of);
            let of = starter(&state.registry, &state.scripts, of)?;
            let script = state.registry.join(connection, &joining, max, now)?;
            state.scripts.running.push(Behalf {
                script,
                of,
                trust: trust.bounded(),
                moved: Vec::new(),
                is_far,
                is_left: false,
            });
            Ok(script)
        })
    }

    /// The scripts that still run after the agent or tool that started them left, for the host to end.
    pub fn scripts_left(&self) -> Vec<ActorId> {
        let state = self.lock();
        let left = state.scripts.running.iter().filter(|behalf| behalf.is_left);
        left.map(|behalf| behalf.script).collect()
    }

    /// Whoever started the script `actor`, while it runs: its questions show where theirs do.
    pub fn acts_for(&self, actor: ActorId) -> Option<ActorId> {
        self.lock().scripts.of(actor).map(|behalf| behalf.of)
    }
}

impl Trust {
    fn bounded(self) -> Self {
        match self {
            Self::Listed(mut paths) => {
                paths.truncate(LISTED_MAX);
                Self::Listed(paths)
            }
            other => other,
        }
    }
}

/// The actor on `of`, who may start a script.
fn starter(registry: &Registry, scripts: &Scripts, of: Connection) -> Result<ActorId, JoinError> {
    let of = registry.on(of).ok_or(JoinError::NoActor)?.id;
    if scripts.of(of).is_some() {
        return Err(JoinError::IsAScript);
    }
    Ok(of)
}

#[cfg(test)]
mod tests {
    use super::same_path;

    #[test]
    fn a_listed_path_names_any_index_with_a_star() {
        assert!(same_path("devices.pw0.uart[*].send", "devices.pw0.uart[12].send"));
        assert!(same_path("session.undo", "session.undo"));
        for (listed, path) in [
            ("devices.pw0.uart[*].send", "devices.pw0.uart[].send"),
            ("devices.pw0.uart[*].send", "devices.pw0.uart[1].send_all"),
            ("devices.pw0.uart[*].send", "devices.pw1.uart[1].send"),
            ("devices.pw0.uart[0].send", "devices.pw0.uart[1].send"),
            ("session.undo", "session.undo.more"),
        ] {
            assert!(!same_path(listed, path), "{listed} is not {path}");
        }
    }
}
