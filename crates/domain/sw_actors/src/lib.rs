//! Actors and their policies by effect: ask, allow or refuse, grants per device, approvals, full auto, the stop
//! switch.
//!
//! [Actors] knows who is on each connection and decides each call the gate brings it ([Actors::rule]): the policy's
//! decision per effect, a grant that covers an asked call, or an approval a person answers. Its other methods are
//! the commands of `sw_actors_api`, each taking the caller's connection and the session time; the crate holds no
//! clock and no transport.

mod approvals;
mod grants;
mod paths;
mod policy;
mod registry;
mod ruling;

pub use approvals::{Settled, Waiter};
pub use paths::{PathRefused, confine};
pub use policy::{Device, counted, default_policy};
pub use registry::{ACTORS_KEPT_MAX, Connection, JoinError, Joining, actor_id};
pub use ruling::{Call, Refusal, Rights, Ruling, clipped};

use std::sync::{Mutex, MutexGuard};
use sw_actors_api::{ACTORS_MAX, ActorsError, ApprovalFilter};
use sw_api_types::{
    ActorId, ActorInfoOwned, ActorKind, AnswerOwned, ApprovalId, ApprovalOwned, ApprovalStateOwned, Face, GrantId, GrantOwned,
    GrantSpecOwned, PolicyOwned, REASON_MAX, SessionSpan, SessionTime,
};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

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
}

struct State {
    registry: registry::Registry,
    policy: PolicyOwned,
    grants: grants::Grants,
    approvals: approvals::Approvals,
}

impl Actors {
    /// The actors with the person `name` at the app's own windows ([Connection::LOCAL]), under the default policy.
    pub fn new(name: &str, settings: Settings, now: SessionTime) -> Result<Self, JoinError> {
        let mut state = State {
            registry: registry::Registry::default(),
            policy: default_policy(),
            grants: grants::Grants::default(),
            approvals: approvals::Approvals::default(),
        };
        let person = Joining { name, kind: ActorKind::Person, face: Face::Ui, client: None };
        state.registry.join(Connection::LOCAL, &person, settings.connected_max.min(ACTORS_MAX), now)?;
        Ok(Self { state: Mutex::new(state), settings })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("a panic while the actors were held poisoned them")
    }

    /// Binds an arriving actor to `connection`.
    pub fn join(&self, connection: Connection, joining: &Joining<'_>, now: SessionTime) -> Result<ActorId, JoinError> {
        self.lock().registry.join(connection, joining, self.settings.connected_max.min(ACTORS_MAX), now)
    }

    /// Unbinds `connection`: its actor's open approvals are withdrawn and an agent's or a tool's grants end.
    pub fn leave(&self, connection: Connection) {
        let mut state = self.lock();
        let Some(id) = state.registry.leave(connection) else { return };
        state.approvals.end_actor(id, &ApprovalStateOwned::Withdrawn);
        if state.registry.get(id).is_some_and(|a| a.kind != ActorKind::Person) {
            state.grants.revoke_actor(id);
        }
    }

    /// The actor on `connection`.
    pub fn me(&self, connection: Connection) -> Result<ActorInfoOwned, ActorsError> {
        self.lock().registry.on(connection).cloned().ok_or(ActorsError::UnknownActor)
    }

    /// An actor known to the process, connected or departed.
    pub fn get(&self, id: ActorId) -> Option<ActorInfoOwned> {
        self.lock().registry.get(id).cloned()
    }

    /// The connected actors, at most [ACTORS_MAX].
    pub fn list(&self) -> Vec<ActorInfoOwned> {
        self.lock().registry.connected_infos().take(ACTORS_MAX).cloned().collect()
    }

    /// The policy in force.
    pub fn policy(&self) -> PolicyOwned {
        self.lock().policy.clone()
    }

    /// Replaces the policy; a person only.
    pub fn set_policy(&self, caller: Connection, policy: PolicyOwned) -> Result<(), ActorsError> {
        let mut state = self.lock();
        person(&state, caller)?;
        state.policy = policy;
        Ok(())
    }

    /// The grants in force.
    pub fn grants(&self, now: SessionTime) -> Vec<GrantOwned> {
        self.lock().grants.list(now)
    }

    /// Grants an actor leave to do what the policy would ask; a person only.
    pub fn grant(&self, caller: Connection, spec: GrantSpecOwned, now: SessionTime) -> Result<GrantId, ActorsError> {
        let mut state = self.lock();
        let by = person(&state, caller)?;
        if state.registry.get(spec.actor).is_none() {
            return Err(ActorsError::UnknownActor);
        }
        state.grants.add(spec, by, now)
    }

    /// Ends a grant; any actor may, as it only takes leave away.
    pub fn revoke(&self, caller: Connection, grant: GrantId) -> Result<(), ActorsError> {
        let mut state = self.lock();
        actor(&state, caller)?;
        state.grants.revoke(grant)
    }

    /// Approvals, newest first.
    pub fn approvals(&self, filter: ApprovalFilter, now: SessionTime) -> Vec<ApprovalOwned> {
        self.lock().approvals.list(filter.actor, filter.pending, now)
    }

    /// Answers a pending approval; a person only.
    pub fn answer(&self, caller: Connection, approval: ApprovalId, answer: AnswerOwned, now: SessionTime) -> Result<(), ActorsError> {
        let mut state = self.lock();
        let by = person(&state, caller)?;
        state.approvals.expire_due(now);
        match answer {
            AnswerOwned::Once => {
                let approved = ApprovalStateOwned::Approved { by, grant: None };
                state.approvals.settle(approval, approved, Settled::Approved { by, grant: None }).map(|_| ())
            }
            AnswerOwned::Grant { ends } => {
                let taken = state.approvals.peek(approval)?;
                let spec = GrantSpecOwned {
                    actor: taken.actor,
                    device: taken.device,
                    effects: taken.asked,
                    ends,
                };
                let grant = Some(state.grants.add(spec, by, now)?);
                let approved = ApprovalStateOwned::Approved { by, grant };
                state.approvals.settle(approval, approved, Settled::Approved { by, grant }).map(|_| ())
            }
            AnswerOwned::Unknown(_) => {
                let why = MaxLen::new("an answer this build does not know".to_owned()).expect("short");
                refuse(&mut state, approval, by, why)
            }
            AnswerOwned::Refuse { why } => refuse(&mut state, approval, by, why),
        }
    }

    /// Switches the stop on for an agent or a tool, or for every one with `None`: its grants end, its open
    /// approvals are refused, and until resumed it may only read. Any actor may stop another.
    pub fn stop(&self, caller: Connection, who: Option<ActorId>) -> Result<(), ActorsError> {
        let mut state = self.lock();
        let by = actor(&state, caller)?;
        let targets: Vec<ActorId> = match who {
            Some(id) => match state.registry.get(id).map(|a| a.kind) {
                None => return Err(ActorsError::UnknownActor),
                Some(ActorKind::Person) => return Err(ActorsError::IsAPerson),
                Some(_) => vec![id],
            },
            None => state.registry.all_mut().filter(|a| a.kind != ActorKind::Person).map(|a| a.id).collect(),
        };
        let why = MaxLen::new("stopped".to_owned()).expect("short");
        for id in targets {
            if let Some(info) = state.registry.get_mut(id) {
                info.stopped = true;
            }
            state.grants.revoke_actor(id);
            state.approvals.end_actor(id, &ApprovalStateOwned::Refused { by, why: why.clone() });
        }
        Ok(())
    }

    /// Switches the stop off for an actor; a person only.
    pub fn resume(&self, caller: Connection, who: ActorId) -> Result<(), ActorsError> {
        let mut state = self.lock();
        person(&state, caller)?;
        let info = state.registry.get_mut(who).ok_or(ActorsError::UnknownActor)?;
        info.stopped = false;
        Ok(())
    }
}

/// Settles `approval` as refused by person `by`.
fn refuse(state: &mut State, approval: ApprovalId, by: ActorId, why: MaxLen<String, REASON_MAX>) -> Result<(), ActorsError> {
    let name = state.registry.get(by).map(|a| a.name.as_str().to_owned()).unwrap_or_default();
    let settled = Settled::Refused { by, name, why: why.as_str().to_owned() };
    state.approvals.settle(approval, ApprovalStateOwned::Refused { by, why }, settled).map(|_| ())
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
