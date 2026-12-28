//! What the actors hold: every list behind one lock, and how a change of it is told.

use crate::paths::Reach;
use crate::policy::default_policy;
use crate::registry::{Connection, JoinError, Joining};
use crate::watch::{Follower, Moved};
use crate::{approvals, grants, kept, places, policy, refusals, registry, scripts, watch};
use std::sync::{Mutex, MutexGuard};
use sw_actors_api::{ACTORS_MAX, ActorsError};
use sw_api_types::{ActorId, ActorKind, ApprovalId, Face, SessionSpan, SessionTime};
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
    pub(crate) settings: Settings,
    pub(crate) watch: watch::Watch,
}

pub(crate) struct State {
    pub(crate) registry: registry::Registry,
    pub(crate) rules: policy::Rules,
    /// The policy changed since [State::take_moved].
    pub(crate) policy_moved: bool,
    pub(crate) grants: grants::Grants,
    /// The grants kept on this PC.
    pub(crate) kept: kept::Kept,
    /// The scripts that run, and on whose behalf.
    pub(crate) scripts: scripts::Scripts,
    pub(crate) approvals: approvals::Approvals,
    /// The questions a person refused lately.
    pub(crate) refusals: refusals::Refusals,
    /// The device each role has or had last.
    pub(crate) places: places::Places,
    /// How far an agent's or a tool's file paths reach.
    pub(crate) reach: Reach,
    /// Hears what moves.
    pub(crate) follower: Option<Follower>,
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
            kept: kept::Kept::default(),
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

    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("a panic while the actors were held poisoned them")
    }

    /// Runs `change` on the state, and tells what moved in it after the lock is let go.
    pub(crate) fn change<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let (out, moved, follower) = {
            let mut state = self.lock();
            let out = change(&mut state);
            (out, state.take_moved(), state.follower.clone())
        };
        self.watch.tell(&moved, follower.as_ref());
        out
    }
}

/// Whether the caller on `connection` is an agent on another PC or its script.
pub(crate) fn is_far(state: &State, connection: Connection) -> bool {
    let actor = state.registry.on(connection);
    state.registry.is_far(connection) || actor.is_some_and(|actor| state.scripts.is_far(actor.id))
}

/// Withdraws `approvals`, whose callers gave them up.
pub(crate) fn withdraw(state: &mut State, approvals: &[ApprovalId]) {
    for approval in approvals {
        if let Some((question, asked)) = state.approvals.withdraw(*approval) {
            state.refusals.taken_back(question, asked);
        }
    }
}

/// The actor on `caller`.
pub(crate) fn actor(state: &State, caller: Connection) -> Result<ActorId, ActorsError> {
    state.registry.on(caller).map(|a| a.id).ok_or(ActorsError::UnknownActor)
}

/// The person on `caller`; an agent or a tool is refused.
pub(crate) fn person(state: &State, caller: Connection) -> Result<ActorId, ActorsError> {
    let info = state.registry.on(caller).ok_or(ActorsError::UnknownActor)?;
    if info.kind == ActorKind::Person {
        Ok(info.id)
    } else {
        Err(ActorsError::NotAPerson)
    }
}
