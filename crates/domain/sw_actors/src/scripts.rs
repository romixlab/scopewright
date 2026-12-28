//! Scripts (SCR-1): a run is an actor of its own, of kind tool, whose calls are ruled by the rights of whoever started
//! it.
//!
//! An agent's script has the agent's rules and grants, and stops with it: once the agent is stopped or gone, what was
//! granted to its script ends too, and the script may only read and take back what it did ([Actors::cleans_up]). A
//! person's script does what the person may do from a panel, without a question for the commands the person saw listed
//! ([Trust]). No script ever makes a permanent change or weakens a protection.

use crate::far::{self, FarText};
use crate::policy::{self, Decided, Device};
use crate::registry::{Connection, JoinError, Joining, Registry};
use crate::state::{Actors, State};
use std::collections::VecDeque;
use sw_actors_api::ACTORS_MAX;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind, Decision, Effects, Face, SessionTime};

/// Most paths [Trust::Listed] holds; a script that lists more asks for the rest.
pub const LISTED_MAX: usize = 256;

/// Most ended runs whose names are kept; past it the oldest is forgotten. The registry forgets departed actors earlier,
/// after [crate::ACTORS_KEPT_MAX] of any kind.
const ENDED_MAX: usize = 1024;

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
    /// The script's name as an actor.
    name: String,
    of: ActorId,
    trust: Trust,
    /// The roles that got another device since it started.
    moved: Vec<String>,
    /// The path of the call the app makes at the end of the run, while it makes it, and what the call does.
    cleans_up: Option<(String, AtEnd)>,
    /// The agent on another PC that started it or wrote any of its text.
    far: FarText,
    /// The agent or tool that started it left, for good: one that joins under its name later is another.
    is_left: bool,
}

/// What a call does that the app makes at the end of a run.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AtEnd {
    /// It takes back what the run did, at a time when the script may still ask.
    TakesBack,
    /// It sets a value the script declared as safe, and that takes back what the run did.
    SafeBack,
    /// It sets another value the script declared as safe.
    Safe,
}

/// The scripts that run.
#[derive(Default)]
pub(crate) struct Scripts {
    running: Vec<Behalf>,
    /// The runs that ended, the oldest first. No later run gets the name of one, and with it its id, as every run has a
    /// number of its own; an agent of a tile, which is named as given, is refused it by [Self::has_ended].
    ended: VecDeque<Ended>,
}

/// What is kept of a run that ended.
struct Ended {
    script: ActorId,
    name: String,
    /// Whoever started it.
    of: ActorId,
    far: FarText,
}

/// How the policy rules a script's call.
pub(crate) struct Ruled {
    /// The decision, permanent changes and weaker protections refused.
    pub(crate) decided: Decided,
    /// Whose grants cover it besides the script's own.
    pub(crate) of: ActorId,
    /// It or whoever started it is stopped, or is an agent that left, and the call takes back nothing the run did.
    pub(crate) stopped: bool,
    /// It takes back what the run did, so it goes out also where no question may be put.
    pub(crate) takes_back: bool,
}

impl Scripts {
    /// Forgets the run `script`, which left, but for its name and whoever started it. An actor that is no script is passed over.
    pub(crate) fn ended(&mut self, script: ActorId) {
        let Some(at) = self.running.iter().position(|behalf| behalf.script == script) else {
            return;
        };
        let ended = self.running.swap_remove(at);
        self.ended.retain(|kept| kept.script != script);
        while self.ended.len() >= ENDED_MAX {
            self.ended.pop_front();
        }
        self.ended.push_back(Ended { script, name: ended.name, of: ended.of, far: ended.far });
    }

    /// Whether `actor` is a script whose run ended.
    pub(crate) fn has_ended(&self, actor: ActorId) -> bool {
        self.ended.iter().any(|kept| kept.script == actor)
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

    /// The runs that are stopped, or whose starter is stopped or left.
    fn to_end(&self, registry: &Registry) -> Vec<ActorId> {
        let is_stopped = |actor| registry.get(actor).is_some_and(|info| info.stopped);
        let is_over = |behalf: &&Behalf| behalf.is_left || is_stopped(behalf.script) || is_stopped(behalf.of);
        self.running.iter().filter(is_over).map(|behalf| behalf.script).collect()
    }

    /// Whether `script` runs for an agent on another PC, or a text that one wrote.
    pub(crate) fn is_far(&self, script: ActorId) -> bool {
        self.of(script).is_some_and(|behalf| behalf.far.is_far())
    }

    /// Whose text `script` writes, also once its run ended; `None` for no script.
    pub(crate) fn far_text_of(&self, script: ActorId) -> Option<&FarText> {
        let ended = || self.ended.iter().find(|kept| kept.script == script).map(|kept| &kept.far);
        self.of(script).map(|behalf| &behalf.far).or_else(ended)
    }

    /// Notes that `script` runs a text that holds `far`.
    pub(crate) fn holds(&mut self, script: ActorId, far: FarText) {
        if let Some(behalf) = self.running.iter_mut().find(|behalf| behalf.script == script) {
            behalf.far = core::mem::take(&mut behalf.far).with(far);
        }
    }

    /// Whose work `actor` does or did: that of whoever started it for a script, also once its run ended, else its own.
    fn works_for(&self, actor: ActorId) -> ActorId {
        let ended = || self.ended.iter().find(|kept| kept.script == actor).map(|kept| kept.of);
        self.starter_of(actor).or_else(ended).unwrap_or(actor)
    }

    fn of(&self, script: ActorId) -> Option<&Behalf> {
        self.running.iter().find(|behalf| behalf.script == script)
    }
}

/// How `state` rules a call of `actor` with `effects` at `path` of `device`; `None` when `actor` is no script.
pub(crate) fn ruled(state: &State, actor: &ActorInfoOwned, (device, path): (Device<'_>, &str), effects: Effects) -> Option<Ruled> {
    let behalf = state.scripts.of(actor.id)?;
    let refused = Decided::REFUSED;
    let Some(starter) = state.registry.get(behalf.of) else {
        return Some(Ruled {
            decided: refused,
            of: behalf.of,
            stopped: true,
            takes_back: false,
        });
    };
    let decided = if policy::is_by_hand(effects) {
        refused
    } else if starter.kind == ActorKind::Person {
        let own = policy::decide(&state.rules, starter, device, effects);
        match own.decision {
            Decision::Allow | Decision::Ask if behalf.covers(device, path) => Decided::ALLOWED,
            Decision::Allow | Decision::Ask => policy::decide(&state.rules, actor, device, effects),
            Decision::Refuse | Decision::Unknown(_) => own,
        }
    } else {
        policy::decide(&state.rules, starter, device, effects)
    };
    let stopped = actor.stopped || starter.stopped || behalf.is_left;
    Some(behalf.ruled(decided, (device, path), stopped))
}

impl Behalf {
    /// What holds for a call at `path` of `device` that is `decided` so, of a run that is `stopped`: when it takes back
    /// what the run did, it needs no question, which nobody would answer in time. A declared safe value that does more
    /// goes out where no question is needed: the stop came after the declaration. What the policy refuses stays refused.
    /// While the run goes on, one that takes back asks where it may ask, and goes out where the person hears no question.
    /// One that the person refused stays refused until the run is stopped.
    fn ruled(&self, decided: Decided, (device, path): (Device<'_>, &str), stopped: bool) -> Ruled {
        let named = self.cleans_up.as_ref().filter(|(named, _)| named == path && !self.has_moved(device));
        let may = matches!(decided.decision, Decision::Allow | Decision::Ask);
        let goes = named.is_some_and(|(_, at_end)| match at_end {
            AtEnd::TakesBack => stopped && may,
            AtEnd::SafeBack => may,
            AtEnd::Safe => decided.decision == Decision::Allow,
        });
        if goes {
            return Ruled {
                decided: Decided::ALLOWED,
                of: self.of,
                stopped: false,
                takes_back: true,
            };
        }
        let takes_back = named.is_some_and(|(_, at_end)| *at_end == AtEnd::TakesBack);
        Ruled { decided, of: self.of, stopped, takes_back }
    }

    /// Whether `device` is a role that got another device since the run started.
    fn has_moved(&self, device: Device<'_>) -> bool {
        matches!(device, Device::Role { name, .. } if self.moved.iter().any(|role| role == name))
    }

    /// Whether a call at `path` of `device` needs no question.
    fn covers(&self, device: Device<'_>, path: &str) -> bool {
        match &self.trust {
            Trust::Every => true,
            Trust::Listed(paths) => !self.has_moved(device) && paths.iter().any(|listed| same_path(listed, path)),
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
            let of = starter(&state.registry, &state.scripts, of)?;
            let far = far::text_by(state, of);
            let script = state.registry.join(connection, &joining, max, now)?;
            let name = state.registry.get(script).map(|info| info.name.as_str().to_owned()).unwrap_or_default();
            state.scripts.running.push(Behalf {
                script,
                name,
                of,
                trust: trust.bounded(),
                moved: Vec::new(),
                cleans_up: None,
                far,
                is_left: false,
            });
            Ok(script)
        })
    }

    /// The app says that the next call of the script on `connection`, at `path`, takes back what its run did: switches
    /// off what it switched on, or writes a property it wrote back or off. Such a call is let through also when the
    /// script or whoever started it is stopped or left, on the device the role had when it started. `None` once the
    /// call is answered. Only the app's own host of the run says this, never a script.
    pub fn cleans_up(&self, connection: Connection, path: Option<&str>) {
        self.ends_with(connection, path.map(|path| (path.to_owned(), AtEnd::TakesBack)));
    }

    /// The app says that the next call of the script on `connection`, at `path`, sets a value the script declared as
    /// safe, on a property its run wrote. One that `is_back` switches it off or is its value from before the run: it
    /// needs no question. Any other goes out after a stop too, when the policy allows it without one. Until
    /// [Self::cleans_up] gets `None`.
    pub fn makes_safe(&self, connection: Connection, path: &str, is_back: bool) {
        let at_end = if is_back { AtEnd::SafeBack } else { AtEnd::Safe };
        self.ends_with(connection, Some((path.to_owned(), at_end)));
    }

    fn ends_with(&self, connection: Connection, call: Option<(String, AtEnd)>) {
        let mut state = self.lock();
        let Some(script) = state.registry.on(connection).map(|info| info.id) else {
            return;
        };
        if let Some(behalf) = state.scripts.running.iter_mut().find(|behalf| behalf.script == script) {
            behalf.cleans_up = call;
        }
    }

    /// Whether a script that the actor on `of` starts may make a call with `effects` on `device`, asked first or not.
    pub fn script_may(&self, of: Connection, device: Device<'_>, effects: Effects) -> bool {
        let state = self.lock();
        state.registry.on(of).is_some_and(|starter| {
            let effects = policy::counted_for(starter.kind, effects);
            let decision = policy::decide(&state.rules, starter, device, effects).decision;
            !policy::is_by_hand(effects) && matches!(decision, Decision::Allow | Decision::Ask)
        })
    }

    /// The scripts that still run after they or whoever started them were stopped, or after the agent or tool that
    /// started them left, for the host to end. Each change of it is told as [Moved::Actors](crate::Moved::Actors).
    pub fn scripts_to_end(&self) -> Vec<ActorId> {
        let state = self.lock();
        state.scripts.to_end(&state.registry)
    }

    /// Whether work that `actor` began may go on: neither it nor whoever started it, for a script, is stopped, and none of
    /// them left that is no person. Each change of it is told as [Moved::Actors](crate::Moved::Actors).
    pub fn goes_on(&self, actor: ActorId) -> bool {
        let state = self.lock();
        let is_here = |actor: ActorId| {
            let info = state.registry.get(actor).filter(|info| !info.stopped);
            info.is_some_and(|info| info.kind == ActorKind::Person || state.registry.is_connected(actor))
        };
        let of = state.scripts.of(actor);
        is_here(actor) && of.is_none_or(|behalf| !behalf.is_left && is_here(behalf.of))
    }

    /// Whoever started the script `actor`, while it runs: its questions show where theirs do.
    pub fn acts_for(&self, actor: ActorId) -> Option<ActorId> {
        self.lock().scripts.of(actor).map(|behalf| behalf.of)
    }

    /// Whether the caller on `connection` may stop work that `actor` began: a person any, everyone else their own, that of
    /// their scripts and, for a script, that of whoever started it. A caller that is not known may stop none.
    pub fn may_stop_work(&self, connection: Connection, actor: ActorId) -> bool {
        let state = self.lock();
        // who calls is here, so it is no script that ended, whatever its id
        let works_for = |caller: ActorId| state.scripts.starter_of(caller).unwrap_or(caller);
        state
            .registry
            .on(connection)
            .is_some_and(|caller| caller.kind == ActorKind::Person || works_for(caller.id) == state.scripts.works_for(actor))
    }

    /// The name of `actor`: one that is here, one that left, or a script whose run ended. Its acts are named by it
    /// long after [Self::list] holds it no more.
    pub fn name_of(&self, actor: ActorId) -> Option<String> {
        let state = self.lock();
        let known = state.registry.get(actor).map(|info| info.name.as_str().to_owned());
        known.or_else(|| state.scripts.ended.iter().find(|kept| kept.script == actor).map(|kept| kept.name.clone()))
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
    use super::{Behalf, ENDED_MAX, FarText, Scripts, Trust, same_path};
    use sw_api_types::ActorId;

    #[test]
    fn the_names_of_ended_runs_never_grow_without_a_limit() {
        let mut scripts = Scripts::default();
        let runs = u64::try_from(ENDED_MAX).expect("a small number") + 1;
        for id in (0..runs).map(ActorId) {
            let name = "power".to_owned();
            scripts.running.push(Behalf {
                script: id,
                name,
                of: ActorId(u64::MAX),
                trust: Trust::Asks,
                moved: Vec::new(),
                cleans_up: None,
                far: FarText::Absent,
                is_left: false,
            });
            scripts.ended(id);
        }
        assert_eq!(scripts.ended.len(), ENDED_MAX, "the oldest went");
        assert_eq!(scripts.ended.front().map(|kept| kept.script), Some(ActorId(1)), "and only that one");
        assert!(scripts.running.is_empty(), "none runs");
    }

    #[test]
    fn an_actor_that_is_no_script_is_not_kept_as_one() {
        let mut scripts = Scripts::default();
        scripts.ended(ActorId(1));
        assert!(scripts.ended.is_empty(), "an agent left");
    }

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
