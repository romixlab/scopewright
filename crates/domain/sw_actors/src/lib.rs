//! Actors and their policies by effect: ask, allow or refuse, grants per device, approvals, full auto, the stop
//! switch.
//!
//! [Actors] knows who is on each connection and decides each call the gate brings it ([Actors::rule]): the policy's
//! decision per effect, a grant that covers an asked call, or an approval a person answers. Its other methods are
//! the commands of `sw_actors_api`, each taking the caller's connection and the session time; the crate holds no
//! clock and no transport.

mod approvals;
mod data;
mod grants;
mod paths;
mod places;
mod policy;
mod project;
mod refusals;
mod registry;
mod ruling;
mod scripts;
mod seen;
mod tile;
mod watch;

pub use approvals::{Settled, Waiter};
pub use data::{DataCall, DataFrom, DataReason, DataRules, FarRefusal, asks, is_decided, is_settled, makers, question, refused_far};
#[cfg(not(target_arch = "wasm32"))]
pub use paths::lies_in;
pub use paths::{Access, PathRefused, Reach, confine, confine_file, confine_unhidden};
pub use places::Bound;
pub use policy::{Device, PERSON_ASKED, counted, counted_for, default_policy};
pub use project::{Named, Nth, ProjectKey};
pub use registry::{ACTORS_KEPT_MAX, Arrival, CONNECTIONS_PER_ACTOR_MAX, Connection, JoinError, Joining, actor_id};
pub use ruling::{ArgsShown, Call, Refusal, Rights, Ruling, clipped, head};
pub use scripts::{LISTED_MAX, Trust};
pub use seen::Seen;
pub use tile::Tile;
pub use watch::{Follower, Moved, WATCHERS_MAX, WatchersFull, Watching};

use std::sync::{Mutex, MutexGuard};
use std::task::Waker;
use sw_actors_api::{ACTORS_MAX, ActorsError, ApprovalFilter};
use sw_api_types::{
    ActorId, ActorInfoOwned, ActorKind, AnswerOwned, ApprovalId, ApprovalOwned, ApprovalStateOwned, Effects, Face, GrantId, GrantOwned,
    GrantSpecOwned, PolicyOwned, REASON_MAX, SessionSpan, SessionTime,
};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// Most connections the actors are on at once.
pub const CONNECTIONS_MAX: usize = ACTORS_MAX * CONNECTIONS_PER_ACTOR_MAX;

/// How long a held call waits for a person by default: five minutes.
pub const APPROVAL_WAIT_DEFAULT: SessionSpan = Nanos::new(300_000_000_000);

/// The settings of the actors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// How long a held call waits for a person's answer before it is refused.
    pub approval_wait: SessionSpan,
    /// Most actors connected at once, at most [ACTORS_MAX].
    pub connected_max: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self { approval_wait: APPROVAL_WAIT_DEFAULT, connected_max: ACTORS_MAX }
    }
}

/// The actors of the process, the policy, the grants and the approvals.
pub struct Actors {
    state: Mutex<State>,
    settings: Settings,
    watch: watch::Watch,
}

struct State {
    registry: registry::Registry,
    rules: policy::Rules,
    /// The policy changed since [State::take_moved].
    policy_moved: bool,
    grants: grants::Grants,
    /// The scripts that run, and on whose behalf.
    scripts: scripts::Scripts,
    approvals: approvals::Approvals,
    /// The questions a person refused lately.
    refusals: refusals::Refusals,
    /// The device each role has or had last.
    places: places::Places,
    /// How far an agent's or a tool's file paths reach.
    reach: Reach,
    /// Hears what moves.
    follower: Option<Follower>,
}

impl State {
    /// What moved since the last call.
    fn take_moved(&mut self) -> Vec<Moved> {
        let policy = std::mem::take(&mut self.policy_moved);
        let actors = self.registry.take_moved() || policy;
        let grants = self.grants.take_moved();
        let approvals = self.approvals.take_moved().into_iter().map(Moved::Approval);
        actors
            .then_some(Moved::Actors)
            .into_iter()
            .chain(grants.then_some(Moved::Grants))
            .chain(approvals)
            .collect()
    }
}

impl Actors {
    /// The actors with the person `name` at the app's own windows ([Connection::LOCAL]), under the default policy.
    pub fn new(name: &str, settings: Settings, now: SessionTime) -> Result<Self, JoinError> {
        let mut state = State {
            registry: registry::Registry::default(),
            rules: policy::Rules::new(default_policy(), |_| None),
            policy_moved: false,
            grants: grants::Grants::default(),
            scripts: scripts::Scripts::default(),
            approvals: approvals::Approvals::default(),
            refusals: refusals::Refusals::default(),
            places: places::Places::default(),
            reach: Reach::default(),
            follower: None,
        };
        let person = Joining { name, kind: ActorKind::Person, face: Face::Ui, client: None };
        state.registry.join(Connection::LOCAL, &person, settings.connected_max.min(ACTORS_MAX), now)?;
        // Nobody follows yet.
        state.take_moved();
        Ok(Self {
            state: Mutex::new(state),
            settings,
            watch: watch::Watch::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("a panic while the actors were held poisoned them")
    }

    /// Runs `change` on the state, and tells what moved in it after the lock is let go.
    fn change<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let (out, moved, follower) = {
            let mut state = self.lock();
            let out = change(&mut state);
            (out, state.take_moved(), state.follower.clone())
        };
        self.watch.tell(&moved, follower.as_ref());
        out
    }

    /// Calls `follower` with each thing that moves from now on, the actors free for what it asks back; it replaces
    /// the one given before. A grant that ends at a time moves when the grants are next looked at.
    pub fn follow(&self, follower: Follower) {
        self.lock().follower = Some(follower);
    }

    /// A number that moves whenever a call starts waiting for a person or stops waiting; read without a lock, so a
    /// window may look at it every frame and read [Self::approvals] only when it moved.
    pub fn waiting_generation(&self) -> u64 {
        self.watch.generation()
    }

    /// Wakes `waker` whenever [Self::waiting_generation] moves, such as a window's repaint, until the answer is
    /// dropped. Each watcher has its own.
    ///
    /// # Errors
    ///
    /// [WatchersFull] when [WATCHERS_MAX] watch already; the one asking then looks at the generation by itself.
    pub fn wake_on_waiting(&self, waker: Waker) -> Result<Watching, WatchersFull> {
        self.watch.wake_with(waker)
    }

    /// Binds an arriving actor to `connection`.
    pub fn join(&self, connection: Connection, joining: &Joining<'_>, now: SessionTime) -> Result<ActorId, JoinError> {
        let max = self.settings.connected_max.min(ACTORS_MAX);
        self.change(|state| state.registry.join(connection, joining, max, now))
    }

    /// Binds the agent of `tile` to `connection` under the name of its tile as given, without a number (AI-27). Another
    /// connection of it, already here from that tile, is the same actor.
    ///
    /// An agent of another tile still here under that name is one whose program ended: it leaves first, with its
    /// approvals and grants, as [Self::leave] says.
    pub fn join_named(
        &self,
        connection: Connection,
        (joining, tile): (&Joining<'_>, Tile),
        now: SessionTime,
    ) -> Result<ActorId, JoinError> {
        let max = self.settings.connected_max.min(ACTORS_MAX);
        self.change(|state| {
            for ended in state.registry.ended_as(joining.name, tile) {
                unbind(state, ended);
            }
            let kept = tile::kept_name(joining.name, Some(tile));
            if state.scripts.has_ended(actor_id(&kept)) {
                return Err(JoinError::NameInUse);
            }
            let is_new = !state.registry.is_connected(actor_id(&kept));
            let id = state.registry.join_named(connection, (joining, tile), max, now)?;
            if is_new {
                // A departed actor may be granted something; the next one of its name starts with nothing.
                end_allowed(state, id, &ApprovalStateOwned::Withdrawn);
            }
            Ok(id)
        })
    }

    /// Binds `connection` to the actor on `of` too, as the person's window binds one connection per tab. Such a one of an
    /// agent or a tool leaves with the last of its own connections.
    pub fn also_on(&self, of: Connection, connection: Connection) -> Result<ActorId, JoinError> {
        self.change(|state| state.registry.also_on(of, connection))
    }

    /// Binds `connection` to the person on `of` as a caller that shows a held call's question where it was made, as
    /// the device API view does (DEV-27): only on such a connection is a person's call held for an answer. An
    /// agent's or a tool's connection is refused.
    ///
    /// A call of which only `unasked` would ask runs at once on it, as persist does from a panel (DEV-34);
    /// [Effects::NONE] asks about all the policy does.
    pub fn also_asking_on(&self, of: Connection, connection: Connection, unasked: Effects) -> Result<ActorId, JoinError> {
        self.change(|state| state.registry.also_asking_on(of, connection, unasked))
    }

    /// Unbinds `connection`: the approvals of the calls it made are withdrawn. When it was its actor's last, the
    /// actor's open approvals are withdrawn too and an agent's or a tool's grants end.
    pub fn leave(&self, connection: Connection) {
        self.change(|state| unbind(state, connection));
    }

    /// The actor on `connection`.
    pub fn me(&self, connection: Connection) -> Result<ActorInfoOwned, ActorsError> {
        self.lock().registry.on(connection).cloned().ok_or(ActorsError::UnknownActor)
    }

    /// Whether the caller on `connection` shows a held call's question itself, as [Self::also_asking_on] joins one.
    pub fn asks_on(&self, connection: Connection) -> bool {
        self.lock().registry.asks_on(connection)
    }

    /// An actor known to the process, connected or departed.
    pub fn get(&self, id: ActorId) -> Option<ActorInfoOwned> {
        self.lock().registry.get(id).cloned()
    }

    /// The name under which a project keeps the actor `id`: that of an agent on another PC names no PC (AI-32).
    pub fn kept_name(&self, id: ActorId) -> Option<String> {
        self.lock().registry.kept_name(id)
    }

    /// The connected actors, at most [ACTORS_MAX].
    pub fn list(&self) -> Vec<ActorInfoOwned> {
        self.lock().registry.connected_infos().take(ACTORS_MAX).cloned().collect()
    }

    /// Which caller is on `connection`, told apart from any that had the number before; `None` while no actor is on it.
    pub fn arrival(&self, connection: Connection) -> Option<Arrival> {
        self.lock().registry.arrival(connection)
    }

    /// The connections an actor is on, at most [CONNECTIONS_MAX].
    pub fn connections(&self) -> Vec<Connection> {
        self.lock().registry.connections().take(CONNECTIONS_MAX).collect()
    }

    /// How far the file paths of the caller on `connection` reach: an agent on another PC and its scripts stay in the
    /// app's folders, whatever the settings say.
    pub fn reach_of(&self, connection: Connection) -> Reach {
        let state = self.lock();
        if is_far(&state, connection) { Reach::NONE } else { state.reach }
    }

    /// Whether the caller on `connection` is an agent on another PC, or a script such an agent started.
    pub fn is_far(&self, connection: Connection) -> bool {
        is_far(&self.lock(), connection)
    }

    /// Sets how far the paths of an agent or a tool of this PC reach, from the app's settings; no command sets it.
    pub fn set_reach(&self, reach: Reach) {
        self.lock().reach = reach;
    }

    /// The policy in force.
    pub fn policy(&self) -> PolicyOwned {
        self.lock().rules.policy().clone()
    }

    /// Replaces the policy; a person only. A rule that names a role is for the device the role has now: when another
    /// device gets the role, an Allow becomes an Ask, while an Ask or a Refuse holds for both.
    pub fn set_policy(&self, caller: Connection, policy: PolicyOwned) -> Result<(), ActorsError> {
        self.change(|state| {
            person(state, caller)?;
            let places = &state.places;
            state.policy_moved |= state.rules.replace(policy, |role| places.key_of(role).map(str::to_owned));
            Ok(())
        })
    }

    /// The grants in force.
    pub fn grants(&self, now: SessionTime) -> Vec<GrantOwned> {
        self.change(|state| state.grants.list(now))
    }

    /// Grants an actor leave to do what the policy would ask; a person only. A grant that names a role is for the
    /// device the role has now, and ends when the role gets another. It counts in `project` alone, and ends as that closes.
    pub fn grant(
        &self,
        caller: Connection,
        (spec, project): (GrantSpecOwned, Named<'_>),
        now: SessionTime,
    ) -> Result<GrantId, ActorsError> {
        self.change(|state| {
            let by = person(state, caller)?;
            if state.registry.get(spec.actor).is_none() {
                return Err(ActorsError::UnknownActor);
            }
            let key = policy::role_of(&spec.device).and_then(|role| state.places.key_of(role)).map(str::to_owned);
            state.grants.add((spec, key), project, by, now)
        })
    }

    /// Ends a grant of an actor the caller sees ([Seen]); any actor may, as it only takes leave away.
    pub fn revoke(&self, caller: Connection, grant: GrantId) -> Result<(), ActorsError> {
        self.change(|state| {
            actor(state, caller)?;
            let seen = seen::by(state, caller);
            state.grants.revoke(grant, |of| seen.has(of))
        })
    }

    /// Approvals, newest first.
    pub fn approvals(&self, filter: ApprovalFilter, now: SessionTime) -> Vec<ApprovalOwned> {
        self.change(|state| state.approvals.list(filter.actor, filter.pending, now))
    }

    /// Answers a pending approval; a person only. One that does not show all of its call can only be refused.
    pub fn answer(&self, caller: Connection, approval: ApprovalId, answer: AnswerOwned, now: SessionTime) -> Result<(), ActorsError> {
        self.change(|state| {
            let by = person(&state, caller)?;
            state.approvals.expire_due(now);
            match answer {
                AnswerOwned::Once => {
                    let taken = state.approvals.approvable(approval)?;
                    state.refusals.approved(&taken.question);
                    let approved = ApprovalStateOwned::Approved { by, grant: None };
                    state.approvals.settle(approval, approved, Settled::Approved { by, grant: None }).map(|_| ())
                }
                AnswerOwned::Grant { ends } => {
                    let taken = state.approvals.approvable(approval)?;
                    if taken.each_time {
                        return Err(ActorsError::AsksEachTime);
                    }
                    let Some(key) = taken.project else {
                        return Err(ActorsError::NoProject);
                    };
                    state.refusals.approved(&taken.question);
                    let spec = GrantSpecOwned {
                        actor: taken.actor,
                        device: taken.device,
                        effects: taken.asked,
                        ends,
                    };
                    let grant = Some(state.grants.add((spec, taken.key), Named { key, name: &taken.name }, by, now)?);
                    let approved = ApprovalStateOwned::Approved { by, grant };
                    state.approvals.settle(approval, approved, Settled::Approved { by, grant }).map(|_| ())
                }
                AnswerOwned::Unknown(_) => {
                    let why = MaxLen::new("an answer this build does not know".to_owned()).expect("short");
                    refuse(state, approval, (by, why), now)
                }
                AnswerOwned::Refuse { why } => refuse(state, approval, (by, why), now),
            }
        })
    }

    /// Switches the stop on for an agent or a tool, or for every one with `None`: its grants end, its open
    /// approvals are refused, and until resumed it may only read. Any actor may stop the ones it sees ([Seen]).
    pub fn stop(&self, caller: Connection, who: Option<ActorId>) -> Result<(), ActorsError> {
        self.change(|state| {
            let by = actor(&state, caller)?;
            let seen = seen::by(state, caller);
            let targets: Vec<ActorId> = match who {
                Some(id) => match state.registry.get(id).filter(|a| seen.has(a.id)).map(|a| a.kind) {
                    None => return Err(ActorsError::UnknownActor),
                    Some(ActorKind::Person) => return Err(ActorsError::IsAPerson),
                    Some(_) => vec![id],
                },
                None => state
                    .registry
                    .all()
                    .filter(|a| a.kind != ActorKind::Person && seen.has(a.id))
                    .map(|a| a.id)
                    .collect(),
            };
            let why = MaxLen::new("stopped".to_owned()).expect("short");
            for id in targets {
                state.registry.set_stopped(id, true).ok_or(ActorsError::UnknownActor)?;
                end_allowed(state, id, &ApprovalStateOwned::Refused { by, why: why.clone() });
            }
            Ok(())
        })
    }

    /// Silences an agent or a tool, for a script the agent or tool that started it; a person only. Its waiting calls and
    /// those of its scripts are refused, and until resumed a call of theirs that would ask is refused without a question.
    pub fn silence(&self, caller: Connection, who: ActorId) -> Result<(), ActorsError> {
        self.change(|state| {
            let by = person(state, caller)?;
            if state.registry.get(who).ok_or(ActorsError::UnknownActor)?.kind == ActorKind::Person {
                return Err(ActorsError::IsAPerson);
            }
            let who = asker(state, who);
            state.registry.set_silenced(who, true).ok_or(ActorsError::UnknownActor)?;
            let why = MaxLen::new("silenced".to_owned()).unwrap_or_default();
            end_asked(state, who, &ApprovalStateOwned::Refused { by, why });
            Ok(())
        })
    }

    /// Lifts the stop of an actor, its silence and the waits of its refused questions, for a script the silence and the
    /// waits of the agent or tool that started it; a person only.
    pub fn resume(&self, caller: Connection, who: ActorId) -> Result<(), ActorsError> {
        self.change(|state| {
            person(state, caller)?;
            let asks = asker(state, who);
            state.registry.set_silenced(asks, false).ok_or(ActorsError::UnknownActor)?;
            state.refusals.forget(state.registry.asker(asks));
            state.registry.set_stopped(who, false).ok_or(ActorsError::UnknownActor)
        })
    }
}

/// Whether the caller on `connection` is an agent on another PC or its script.
fn is_far(state: &State, connection: Connection) -> bool {
    let actor = state.registry.on(connection);
    state.registry.is_far(connection) || actor.is_some_and(|actor| state.scripts.is_far(actor.id))
}

/// `text` as a text of at most `MAX` bytes, `None` for a longer one.
fn fit<const MAX: usize>(text: &str) -> Option<MaxLen<String, MAX>> {
    MaxLen::new(text.to_owned()).ok()
}

/// Unbinds `connection`, and withdraws what [Actors::leave] says.
fn unbind(state: &mut State, connection: Connection) {
    withdraw(state, &state.approvals.pending_of(connection, &[]));
    let Some(id) = state.registry.leave(connection) else { return };
    let mut of = state.scripts.started_by(id);
    of.push(id);
    withdraw(state, &state.approvals.pending_of(connection, &of));
    if state.registry.get(id).is_some_and(|a| a.kind != ActorKind::Person) {
        end_allowed(state, id, &ApprovalStateOwned::Withdrawn);
        state.scripts.left(id);
    }
    state.scripts.ended(id);
}

/// Withdraws `approvals`, whose callers gave them up.
fn withdraw(state: &mut State, approvals: &[ApprovalId]) {
    for approval in approvals {
        if let Some((question, asked)) = state.approvals.withdraw(*approval) {
            state.refusals.taken_back(question, asked);
        }
    }
}

/// Ends the grants of the agent or tool `id` and of the scripts it started, and settles their open
/// approvals as `settled`.
fn end_allowed(state: &mut State, id: ActorId, settled: &ApprovalStateOwned) {
    for id in core::iter::once(id).chain(state.scripts.started_by(id)) {
        state.grants.revoke_actor(id);
    }
    end_asked(state, id, settled);
}

/// Settles the open approvals of the agent or tool `id` and of the scripts it started as `settled`.
fn end_asked(state: &mut State, id: ActorId, settled: &ApprovalStateOwned) {
    for id in core::iter::once(id).chain(state.scripts.started_by(id)) {
        state.approvals.end_actor(id, settled);
    }
}

/// Whose questions those of `who` count as: for the script of an agent or a tool its starter, else `who`.
fn asker(state: &State, who: ActorId) -> ActorId {
    let starter = state.scripts.starter_of(who).and_then(|id| state.registry.get(id));
    starter.filter(|starter| starter.kind != ActorKind::Person).map_or(who, |starter| starter.id)
}

/// Settles `approval` as refused by person `by` at `now`; the same question then waits before it is put again, unless it
/// was a person's own or of their script.
fn refuse(
    state: &mut State,
    approval: ApprovalId,
    (by, why): (ActorId, MaxLen<String, REASON_MAX>),
    now: SessionTime,
) -> Result<(), ActorsError> {
    let name = state.registry.get(by).map(|a| a.name.as_str().to_owned()).unwrap_or_default();
    let settled = Settled::Refused { by, name, why: why.as_str().to_owned() };
    let taken = state.approvals.settle(approval, ApprovalStateOwned::Refused { by, why }, settled)?;
    state.refusals.refused(taken.question, now);
    Ok(())
}

/// The actor on `caller`.
fn actor(state: &State, caller: Connection) -> Result<ActorId, ActorsError> {
    state.registry.on(caller).map(|a| a.id).ok_or(ActorsError::UnknownActor)
}

/// The person on `caller`; an agent or a tool is refused.
fn person(state: &State, caller: Connection) -> Result<ActorId, ActorsError> {
    let info = state.registry.on(caller).ok_or(ActorsError::UnknownActor)?;
    if info.kind == ActorKind::Person {
        Ok(info.id)
    } else {
        Err(ActorsError::NotAPerson)
    }
}

#[cfg(test)]
mod tests;
