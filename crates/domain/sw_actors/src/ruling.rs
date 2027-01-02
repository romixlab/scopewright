//! The gate's question to the actors: may this call run, and on whose authority.

use crate::approvals::{Opening, Waiter};
use crate::call::{Call, Rights};
use crate::far::{self, FarText};
use crate::kept::{self, Entry, Scope, Store};
use crate::policy::{self, Device};
use crate::refusals::Question;
use crate::registry::Connection;
use crate::scripts;
use crate::state::{Actors, State, withdraw};
use crate::texts::{clipped, fit, shown_name};
use crate::tile::Tile;
use std::sync::Arc;
use sw_api_types::{
    APPROVAL_ARGS_MAX, ActorId, ActorInfoOwned, ActorKind, ApprovalId, ApprovalOwned, ApprovalStateOwned, Authority, Decision,
    DeviceKeyOwned, DeviceMatchOwned, Effects, GrantId, NotKept, PATH_MAX, PC_MAX, RoleOwned, SAYS_MAX, SessionSpan, SessionTime,
};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The answer to a [Call].
#[derive(Debug)]
pub enum Ruling {
    /// It runs now.
    Allow {
        /// Who calls.
        actor: ActorId,
        /// What lets it.
        via: Authority,
    },
    /// It waits for a person's answer.
    Held {
        /// Who calls.
        actor: ActorId,
        /// The approval opened for it.
        approval: ApprovalId,
        /// When the approval expires.
        expires: SessionTime,
        /// The answer, when it comes.
        waiter: Waiter,
    },
    /// It is refused.
    Refuse {
        /// Who called, if the connection has an actor.
        actor: Option<ActorId>,
        /// Why.
        why: Refusal,
    },
}

/// Why a call was refused before it ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No actor joined on the connection.
    NoActor {
        /// The connection.
        connection: Connection,
    },
    /// Only a person may make the call.
    NeedsPerson,
    /// The actor is stopped; it may only read.
    Stopped,
    /// The person silenced the actor, or whoever started it: it may ask nothing.
    Silenced,
    /// The person refused the same question; it may be put again after this long.
    RefusedBefore {
        /// How long it still waits.
        wait: SessionSpan,
    },
    /// The same question was put and taken back; it may be put again after this long.
    TakenBack {
        /// How long it still waits.
        wait: SessionSpan,
    },
    /// The policy refuses these effects.
    Policy {
        /// The effects the call counts as.
        effects: Effects,
    },
    /// The actor already waits on as many approvals as it may.
    Overloaded,
    /// Its question must be answered each time, and shows nowhere on this connection of a person.
    Unshown,
    /// The path is longer than an approval holds.
    PathTooLong,
    /// The session clock is past the range an expiry can be written in.
    Clock,
}

impl Refusal {
    /// The whole text of one that says the same each time; `None` for one that names what it is about.
    const fn fixed(&self) -> Option<&'static str> {
        Some(match self {
            Self::NeedsPerson => "needs a person",
            Self::Stopped => "the actor is stopped",
            Self::Silenced => "the person must allow this call, and lets this actor ask nothing",
            Self::Unshown => "the person must allow this call each time, and no question can be shown here: choose it in a menu",
            Self::Clock => "the session clock is out of range",
            Self::NoActor { .. }
            | Self::RefusedBefore { .. }
            | Self::TakenBack { .. }
            | Self::Policy { .. }
            | Self::Overloaded
            | Self::PathTooLong => return None,
        })
    }
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoActor { connection } => write!(f, "no actor on connection {}", connection.0),
            Self::RefusedBefore { wait } => {
                let seconds = wait.get() / 1_000_000_000 + 1;
                write!(f, "the person refused this call; it may ask again in {seconds} s")
            }
            Self::TakenBack { wait } => {
                let seconds = wait.get() / 1_000_000_000 + 1;
                write!(f, "this call just asked the person and was given up; it may ask again in {seconds} s")
            }
            Self::Policy { effects } => write!(f, "the policy refuses {effects:?}"),
            Self::Overloaded => write!(f, "{} approvals are open already", sw_api_types::APPROVALS_OPEN_MAX),
            Self::PathTooLong => write!(f, "the path is longer than {PATH_MAX} bytes"),
            Self::NeedsPerson | Self::Stopped | Self::Silenced | Self::Unshown | Self::Clock => {
                f.write_str(self.fixed().expect("each of these says the same each time"))
            }
        }
    }
}

impl core::error::Error for Refusal {}

/// Whether the person's question of `call` would show nowhere, so it runs unasked: a person's call is held only
/// where its question shows; elsewhere (the palette, a shortcut) it runs as before the person rules. A read, a
/// stream open or a property read never asks a person (DEV-27). A caller may leave out effects: when all that
/// `asked` are among them, the call runs too (DEV-34).
fn unseen(state: &State, actor: &ActorInfoOwned, call: &Call<'_>, effects: Effects, asked: Effects) -> bool {
    if call.rights == Rights::AsksAnyone {
        // what the caller leaves out of its other questions is not left out of this one
        return actor.kind == ActorKind::Person && state.registry.unasked_on(call.connection).is_none();
    }
    let left_out = || state.registry.unasked_on(call.connection).is_none_or(|unasked| unasked.contains(asked));
    actor.kind == ActorKind::Person && (effects.is_read() || left_out())
}

/// Whether a person's call with `rights`, whose question shows nowhere, runs without it, or why not.
fn unshown(rights: Rights) -> Result<(), Refusal> {
    if rights == Rights::AsksAnyone {
        Err(Refusal::Unshown)
    } else {
        Ok(())
    }
}

/// `decided`, or leave where the built-in policy alone asks, for nothing but the effects that [Rights::Settled] names.
fn settled(decided: policy::Decided, rights: Rights) -> policy::Decided {
    let Rights::Settled(effects) = rights else {
        return decided;
    };
    let is_covered = decided.decision == Decision::Ask && !decided.asked.is_empty() && effects.contains(decided.asked);
    if is_covered && decided.written == Effects::NONE {
        policy::Decided::ALLOWED
    } else {
        decided
    }
}

/// `decided`, or a question where `call` of an actor of `kind` with `effects` asks each time. A person is asked where the caller
/// shows its own questions (DEV-27).
fn asked_first(state: &State, decided: policy::Decided, call: &Call<'_>, (kind, effects): (ActorKind, Effects)) -> policy::Decided {
    let shows = || call.rights == Rights::Asks && state.registry.unasked_on(call.connection).is_some();
    let is_asked = kind != ActorKind::Person || call.rights == Rights::AsksAnyone || shows();
    let asks = call.asks_each_time() && is_asked && decided.decision == Decision::Allow;
    if asks {
        policy::Decided { decision: Decision::Ask, asked: effects, ..decided }
    } else {
        decided
    }
}

impl Actors {
    /// Decides a call: allowed by the policy or a grant, held for a person's answer, or refused.
    ///
    /// Where a grant kept on this PC could answer a question, its list is read, a small file, with the actors free meanwhile;
    /// then all is decided anew. A call that would not ask reads nothing.
    pub fn rule(&self, call: &Call<'_>, now: SessionTime) -> Ruling {
        let wait = self.settings.approval_wait;
        let mut kept: Option<Vec<Entry>> = None;
        loop {
            match self.change(|state| ruled(state, call, kept.as_deref(), (now, wait))) {
                // one that does not read grants nothing; the page of the kept grants says why
                Step::Reads(store) => kept = Some(store.read().unwrap_or_default()),
                Step::Done(ruling) => return ruling,
                Step::Used(ruling, uses) => {
                    uses.iter().for_each(|used| used.store.used(&used.entry, used.at));
                    return ruling;
                }
            }
        }
    }

    /// Settles a held call as expired: its wait ran out.
    pub fn expire(&self, approval: ApprovalId) {
        self.change(|state| state.approvals.expire(approval));
    }

    /// Settles a held call as withdrawn: its caller gave up waiting. The same question is put at most once in 10 s.
    pub fn withdraw(&self, approval: ApprovalId) {
        self.change(|state| withdraw(state, &[approval]));
    }
}

/// How far a call is decided.
enum Step {
    /// It is.
    Done(Ruling),
    /// It is, by kept grants whose uses are to be written.
    Used(Ruling, Vec<kept::Use>),
    /// It would ask, unless the kept grants of this list answer it: they are read first.
    Reads(Arc<Store>),
}

/// Whether a call with `rights` of an actor of `kind` runs by its rights alone, or why not; `None` where the policy decides.
fn by_rights(rights: Rights, kind: ActorKind) -> Option<Result<(), Refusal>> {
    match rights {
        Rights::Gives if kind != ActorKind::Person => Some(Err(Refusal::NeedsPerson)),
        Rights::Gives | Rights::TakesAway => Some(Ok(())),
        Rights::Policy | Rights::Asks | Rights::AsksAnyone | Rights::Settled(_) => None,
    }
}

/// Decides `call` at `now`, whose question waits at most `wait`. `kept` are the grants kept on this PC, once read.
fn ruled(state: &mut State, call: &Call<'_>, kept: Option<&[Entry]>, (now, wait): (SessionTime, SessionSpan)) -> Step {
    let Some(actor) = state.registry.on(call.connection).cloned() else {
        return Step::Done(Ruling::Refuse {
            actor: None,
            why: Refusal::NoActor { connection: call.connection },
        });
    };
    let refuse = |why| Step::Done(Ruling::Refuse { actor: Some(actor.id), why });
    let allow = || Step::Done(Ruling::Allow { actor: actor.id, via: Authority::Policy });
    if let Some(ruled) = by_rights(call.rights, actor.kind) {
        return ruled.map_or_else(refuse, |()| allow());
    }
    let effects = policy::counted_for(actor.kind, call.effects);
    let script = scripts::ruled(state, &actor, (call.device, call.path), effects);
    let is_stopped = script.as_ref().map_or(actor.stopped, |script| script.stopped);
    if is_stopped && (effects != Effects::READ || call.reads.is_some()) {
        return refuse(Refusal::Stopped);
    }
    let of = script.as_ref().map_or(actor.id, |script| script.of);
    let takes_back = script.as_ref().is_some_and(|script| script.takes_back);
    // A script keeps the questions of the policy: the setting is about agents themselves.
    let by_itself = || settled(policy::decide(&state.rules, &actor, call.device, effects), call.rights);
    let decided = script.map_or_else(by_itself, |script| script.decided);
    let decided = asked_first(state, decided, call, (actor.kind, effects));
    let unseen = unseen(state, &actor, call, effects, decided.asked);
    match decided.decision {
        Decision::Allow if call.reads.is_none() => allow(),
        Decision::Ask if unseen => unshown(call.rights).map_or_else(refuse, |()| allow()),
        Decision::Refuse | Decision::Unknown(_) => refuse(Refusal::Policy { effects }),
        Decision::Allow | Decision::Ask => {
            let asks = decided.decision == Decision::Ask;
            let scope = kept::scope_of(state, call, of, (decided.asked, decided.written));
            let files = call.reads.map(|_file| for_files(state, actor.id, asks && call.asks_each_time()));
            let asking = Asking {
                actor: &actor,
                of,
                takes_back,
                effects,
                asked: asks.then_some(decided.asked),
                scope,
                files,
                kept,
            };
            ask(state, call, asking, (now, wait))
        }
    }
}

/// The scope of a yes to reading files, made for `actor`; none is kept for a call that asks `each_time`.
fn for_files(state: &State, actor: ActorId, each_time: bool) -> Result<Scope, NotKept> {
    if each_time {
        return Err(NotKept::EachTime);
    }
    kept::files_scope(state, actor)
}

/// A call that asks, and whose it is.
struct Asking<'a> {
    actor: &'a ActorInfoOwned,
    /// On whose behalf it is made: the script's starter, else the actor.
    of: ActorId,
    /// It is one of a script that takes back what its run did.
    takes_back: bool,
    /// The effects it counts as.
    effects: Effects,
    /// Those that ask; `None` where the policy lets the call run, and only the file it reads asks.
    asked: Option<Effects>,
    /// For whom and what a yes for always to them is kept, or why it is not.
    scope: Result<Scope, NotKept>,
    /// The same of a yes to reading the file, while that asks.
    files: Option<Result<Scope, NotKept>>,
    /// The grants kept on this PC, once read.
    kept: Option<&'a [Entry]>,
}

/// Decides `call` that asks for its effects, for the file it reads, or for both: grants cover all of that, or it waits for a
/// person at most `wait` from `now`. None covers effects that ask each time, and none for effects covers a file. One of a
/// script that takes back what its run did goes out where no question may be put, but for one that the person refused.
fn ask(state: &mut State, call: &Call<'_>, mut asking: Asking<'_>, (now, wait): (SessionTime, SessionSpan)) -> Step {
    let (actor, of) = (asking.actor, asking.of);
    let allow = |via| Ruling::Allow { actor: actor.id, via };
    let mut by = None;
    if let Some(asked) = asking.asked
        && !call.asks_each_time()
        && let Some(project) = call.project
    {
        by = state.grants.cover_either((actor.id, of), (project.key, call.device), asked, now);
        asking.asked = by.is_none().then_some(asked);
    }
    let (kept, uses) = match by_kept(state, &mut asking, now) {
        Ok(covered) => covered,
        Err(unread) => return Step::Reads(unread),
    };
    if let (None, None, Some(grant)) = (asking.asked, &asking.files, by.or(kept)) {
        return Step::Used(allow(Authority::Grant(grant)), uses);
    }
    let question = Question { asker: state.registry.asker(of), path: call.path.to_owned() };
    Step::Done(match unheard(state, (actor, of), &question, now) {
        Some(_) if goes_unheard(state, call.rights, &asking, &question) => allow(Authority::Policy),
        Some(why) => Ruling::Refuse { actor: Some(actor.id), why },
        None => hold(state, call, (question, asking), now, wait),
    })
}

/// Whether a call with `rights` runs although nobody would hear its `question`: what a script's run did is taken back all the
/// same. A refusal was heard, and holds.
fn goes_unheard(state: &State, rights: Rights, asking: &Asking<'_>, question: &Question) -> bool {
    asking.takes_back && rights != Rights::AsksAnyone && asking.files.is_none() && !state.refusals.is_refused(question)
}

/// Takes out of `asking` what the grants kept on this PC cover at `now`: one of them, and the uses to write.
///
/// # Errors
///
/// Their list, which must be read first.
fn by_kept(state: &mut State, asking: &mut Asking<'_>, now: SessionTime) -> Result<(Option<GrantId>, Vec<kept::Use>), Arc<Store>> {
    let mut uses = Vec::new();
    let effects = asking.asked.zip(asking.scope.as_ref().ok());
    let files = asking.files.as_ref().and_then(|scope| scope.as_ref().ok()).map(|scope| (Effects::NONE, scope));
    let Some(store) = state.kept.store().filter(|_| effects.is_some() || files.is_some()) else {
        return Ok((None, uses));
    };
    let list = asking.kept.ok_or(store)?;
    let mut covered = |of: Option<(Effects, &Scope)>| {
        let (grant, used) = of.and_then(|(asked, scope)| kept::cover(state, (list, scope), asked, now))?;
        uses.extend(used);
        Some(grant)
    };
    let (effects, files) = (covered(effects), covered(files));
    if effects.is_some() {
        asking.asked = None;
    }
    if files.is_some() {
        asking.files = None;
    }
    Ok((effects.or(files), uses))
}

/// Why the person is not asked `question` of `actor`, made for `of`, at `now`; `None` when they are, as always about their
/// own call.
fn unheard(state: &State, (actor, of): (&ActorInfoOwned, ActorId), question: &Question, now: SessionTime) -> Option<Refusal> {
    if actor.kind == ActorKind::Person {
        return None;
    }
    if actor.silenced || state.registry.get(of).is_some_and(|of| of.silenced) {
        return Some(Refusal::Silenced);
    }
    let waits = state.refusals.waits(question, now)?;
    let wait = waits.until.coord.saturating_sub(now.coord);
    Some(if waits.is_refused {
        Refusal::RefusedBefore { wait }
    } else {
        Refusal::TakenBack { wait }
    })
}

/// Opens an approval for `call`, which asks `question`: about the file it reads while that asks, and then about its effects
/// too, for this call alone.
fn hold(state: &mut State, call: &Call<'_>, (question, asking): (Question, Asking<'_>), now: SessionTime, wait: SessionSpan) -> Ruling {
    let (actor, asked) = (asking.actor.id, asking.asked.unwrap_or(Effects::NONE));
    let asks_for_file = asking.files.is_some();
    let scope = asking.files.unwrap_or(asking.scope);
    let refuse = |why| Ruling::Refuse { actor: Some(actor), why };
    let Some(expires) = now.checked_add(wait) else {
        return refuse(Refusal::Clock);
    };
    let Ok(path) = MaxLen::new(call.path.to_owned()) else {
        return refuse(Refusal::PathTooLong);
    };
    let (role, key) = match call.device {
        Device::App => (None, None),
        Device::Role { name, key } => (fit(name).map(RoleOwned), key),
    };
    let whole = call.args.text();
    let args = clipped(whole, APPROVAL_ARGS_MAX);
    let (instructions, unnamed) = call.shown_instructions();
    let (reads, unread) = if asks_for_file { call.shown_file() } else { (None, 0) };
    let cut = u32::try_from(whole.len() - args.len() + unnamed + unread).unwrap_or(u32::MAX);
    let device = role.clone().map_or(DeviceMatchOwned::App, DeviceMatchOwned::Role);
    let pc = runs_on(state, (actor, asking.of), asks_for_file);
    let approval = ApprovalOwned {
        id: ApprovalId(0),
        actor,
        path,
        args: MaxLen::new(args).expect("clipped to APPROVAL_ARGS_MAX"),
        args_hidden: call.args.hidden().saturating_add(Bytes::new(cut)),
        effects: asking.effects,
        role,
        device: key.and_then(fit).map(DeviceKeyOwned),
        session: call.project.map(|project| project.key.session),
        project: call.project.map(|project| shown_name(project.name)).unwrap_or_default(),
        asked: now,
        expires,
        state: ApprovalStateOwned::Pending,
        grants: (!call.asks_each_time() && !asks_for_file).then_some(asked),
        instructions,
        reads,
        once: call.once,
        runs_on: pc.map(|pc| MaxLen::new(clipped(&pc, PC_MAX)).expect("clipped to PC_MAX")),
        keeps: kept::shown(&scope),
        says: MaxLen::new(clipped(call.says, SAYS_MAX)).expect("clipped to SAYS_MAX"),
    };
    let opening = Opening {
        approval,
        connection: call.connection,
        project: call.project.map(|project| project.key),
        device,
        key: key.map(str::to_owned),
        asked,
        scope,
        question,
    };
    match state.approvals.open(opening, now) {
        Some((approval, waiter)) => Ruling::Held { actor, approval, expires, waiter },
        None => refuse(Refusal::Overloaded),
    }
}

/// The other PC that a call of `actor`, made for `of`, comes from; where it asks for a file, that of the agent that wrote the
/// script.
fn runs_on(state: &State, (actor, of): (ActorId, ActorId), asks_for_file: bool) -> Option<String> {
    let started = || state.registry.tile_of(of).and_then(Tile::pc).map(str::to_owned);
    match far::text_by(state, actor) {
        FarText::Of { pc, .. } if asks_for_file => Some(pc),
        _ => started(),
    }
}
