//! The gate's question to the actors: may this call run, and on whose authority.

use crate::approvals::{Opening, Waiter};
use crate::policy::{self, Device};
use crate::project::Named;
use crate::refusals::Question;
use crate::registry::Connection;
use crate::{Actors, State, fit, scripts};
use sw_api_types::{
    APPROVAL_ARGS_MAX, ActorId, ActorInfoOwned, ActorKind, ApprovalId, ApprovalOwned, ApprovalStateOwned, Authority, Decision,
    DeviceKeyOwned, DeviceMatchOwned, Effects, INSTRUCTION_FILES_MAX, INSTRUCTION_PATH_MAX, InstructionFileOwned, PATH_MAX, RoleOwned,
    SESSION_NAME_MAX, SessionSpan, SessionTime,
};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// A call the gate asks about.
#[derive(Debug, Clone, Copy)]
pub struct Call<'a> {
    /// The connection it came on.
    pub connection: Connection,
    /// The app, or the device it reaches.
    pub device: Device<'a>,
    /// Its dotted path, as the approval shows it.
    pub path: &'a str,
    /// Its arguments, read as text once an approval shows them.
    pub args: &'a dyn ArgsShown,
    /// The project it runs in; `None` for a call for none.
    pub project: Option<Named<'a>>,
    /// Whether a yes to it counts for the calls like it that its caller makes later.
    pub once: bool,
    /// The effects it declares; [policy::counted] decides what they count as.
    pub effects: Effects,
    /// How it touches the actors' rights, which decides whether the policy is asked at all.
    pub rights: Rights,
    /// The whole paths of the files it writes that an agent's program follows as instructions; with any, a call of
    /// anyone but a person asks as [Rights::Asks] does.
    pub instructions: &'a [String],
}

/// The arguments of a call as an approval shows them. The gate asks for them only as it holds a call for a person: a
/// call may carry thousands of values, and most calls run at once.
pub trait ArgsShown: core::fmt::Debug {
    /// Their text, or why there is none.
    fn text(&self) -> &str;

    /// How much of them the text leaves out, or that they cannot be read; anything but 0 can only be refused.
    fn hidden(&self) -> Bytes<u32>;
}

/// A text, and how much it leaves out.
impl ArgsShown for (&str, Bytes<u32>) {
    fn text(&self) -> &str {
        self.0
    }

    fn hidden(&self) -> Bytes<u32> {
        self.1
    }
}

/// How a call touches what actors may do. The hard rules for the `actors` commands come before the policy, so no
/// policy can lock the person out of answering, granting, resuming or editing it, nor anyone out of a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rights {
    /// An ordinary call: the policy decides.
    Policy,
    /// It changes who may do what (set a policy, grant, answer, resume): a person's runs, anyone else's is refused.
    Gives,
    /// It reaches past the caller's own project: a person's is ruled as any call, anyone else's asks a person even where
    /// the policy allows it, and each time: no grant covers it.
    Asks,
    /// A setting of the person says when it asks, and it does not ask now: where a rule of the built-in policy asks before
    /// it for persisting alone, it runs. A rule a person wrote holds, and so does a refusal and a question for any other
    /// effect or for a file of instructions. A script's call is ruled as under [Self::Policy].
    Settled,
    /// It only takes rights away (stop, revoke): it runs for any actor, a stopped one too.
    TakesAway,
}

impl Call<'_> {
    /// Whether it asks each time, so no grant covers it.
    fn asks_each_time(&self) -> bool {
        self.rights == Rights::Asks || !self.instructions.is_empty()
    }

    /// What an approval shows of its `instructions`, and how many bytes of them it leaves out.
    fn shown_instructions(&self) -> (InstructionFiles, usize) {
        let fits = |file: &&String| file.len() <= INSTRUCTION_PATH_MAX;
        let (shown, over): (Vec<&String>, Vec<&String>) = self.instructions.iter().partition(fits);
        let (shown, more) = shown.split_at(shown.len().min(INSTRUCTION_FILES_MAX));
        let texts = shown
            .iter()
            .filter_map(|file| MaxLen::new((*file).clone()).ok())
            .map(InstructionFileOwned)
            .collect();
        let hidden = over.iter().chain(more).map(|file| file.len()).sum();
        (MaxLen::new(texts).expect("cut to INSTRUCTION_FILES_MAX"), hidden)
    }
}

/// The files an approval names in `instructions`.
type InstructionFiles = MaxLen<Vec<InstructionFileOwned>, INSTRUCTION_FILES_MAX>;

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
    /// The path is longer than an approval holds.
    PathTooLong,
    /// The session clock is past the range an expiry can be written in.
    Clock,
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoActor { connection } => write!(f, "no actor on connection {}", connection.0),
            Self::NeedsPerson => f.write_str("needs a person"),
            Self::Stopped => f.write_str("the actor is stopped"),
            Self::Silenced => f.write_str("the person must allow this call, and lets this actor ask nothing"),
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
            Self::Clock => f.write_str("the session clock is out of range"),
        }
    }
}

impl core::error::Error for Refusal {}

/// Whether the person's question of `call` would show nowhere, so it runs unasked: a person's call is held only
/// where its question shows; elsewhere (the palette, a shortcut) it runs as before the person rules. A read, a
/// stream open or a property read never asks a person (DEV-27). A caller may leave out effects: when all that
/// `asked` are among them, the call runs too (DEV-34).
fn unseen(state: &State, actor: &ActorInfoOwned, call: &Call<'_>, effects: Effects, asked: Effects) -> bool {
    let left_out = || state.registry.unasked_on(call.connection).is_none_or(|unasked| unasked.contains(asked));
    actor.kind == ActorKind::Person && (effects.is_read() || left_out())
}

/// `decided`, or leave where the built-in policy alone asks, for persisting alone, a call that a setting [Rights::Settled].
fn settled(decided: policy::Decided, rights: Rights) -> policy::Decided {
    let asks_to_persist = decided.decision == Decision::Ask && decided.asked == Effects::PERSIST;
    if rights == Rights::Settled && asks_to_persist && decided.written == Effects::NONE {
        policy::Decided::ALLOWED
    } else {
        decided
    }
}

/// `decided`, or a question where the call of a `kind` with `effects` asks `each_time`.
fn asked_first(decided: policy::Decided, each_time: bool, (kind, effects): (ActorKind, Effects)) -> policy::Decided {
    let asks = each_time && kind != ActorKind::Person && decided.decision == Decision::Allow;
    if asks {
        policy::Decided { decision: Decision::Ask, asked: effects, ..decided }
    } else {
        decided
    }
}

impl Actors {
    /// Decides a call: allowed by the policy or a grant, held for a person's answer, or refused.
    pub fn rule(&self, call: &Call<'_>, now: SessionTime) -> Ruling {
        let wait = self.settings.approval_wait;
        self.change(|state| {
            let Some(actor) = state.registry.on(call.connection).cloned() else {
                return Ruling::Refuse {
                    actor: None,
                    why: Refusal::NoActor { connection: call.connection },
                };
            };
            let refuse = |why| Ruling::Refuse { actor: Some(actor.id), why };
            match call.rights {
                Rights::Gives if actor.kind != ActorKind::Person => return refuse(Refusal::NeedsPerson),
                Rights::Gives | Rights::TakesAway => return Ruling::Allow { actor: actor.id, via: Authority::Policy },
                Rights::Policy | Rights::Asks | Rights::Settled => {}
            }
            let effects = policy::counted_for(actor.kind, call.effects);
            let script = scripts::ruled(state, &actor, (call.device, call.path), effects);
            let is_stopped = script.as_ref().map_or(actor.stopped, |script| script.stopped);
            if is_stopped && effects != Effects::READ {
                return refuse(Refusal::Stopped);
            }
            let of = script.as_ref().map_or(actor.id, |script| script.of);
            let takes_back = script.as_ref().is_some_and(|script| script.takes_back);
            // A script keeps the questions of the policy: the setting is about agents themselves.
            let by_itself = || settled(policy::decide(&state.rules, &actor, call.device, effects), call.rights);
            let decided = script.map_or_else(by_itself, |script| script.decided);
            let decided = asked_first(decided, call.asks_each_time(), (actor.kind, effects));
            let unseen = unseen(state, &actor, call, effects, decided.asked);
            match decided.decision {
                Decision::Allow => Ruling::Allow { actor: actor.id, via: Authority::Policy },
                Decision::Ask if unseen => Ruling::Allow { actor: actor.id, via: Authority::Policy },
                Decision::Refuse | Decision::Unknown(_) => refuse(Refusal::Policy { effects }),
                Decision::Ask => ask(state, call, (&actor, of, takes_back), (effects, decided.asked), (now, wait)),
            }
        })
    }

    /// Settles a held call as expired: its wait ran out.
    pub fn expire(&self, approval: ApprovalId) {
        self.change(|state| state.approvals.expire(approval));
    }

    /// Settles a held call as withdrawn: its caller gave up waiting. The same question is put at most once in 10 s.
    pub fn withdraw(&self, approval: ApprovalId) {
        self.change(|state| crate::withdraw(state, &[approval]));
    }
}

/// Decides the call of `actor`, made for `of`, that counts as `effects`, of which `asked` ask: a grant covers it, unless it
/// asks each time, or it waits for a person at most `wait` from `now`. One of a script that `takes_back` what its run did
/// goes out where no question may be put, but for one that the person refused.
fn ask(
    state: &mut State,
    call: &Call<'_>,
    (actor, of, takes_back): (&ActorInfoOwned, ActorId, bool),
    (effects, asked): (Effects, Effects),
    (now, wait): (SessionTime, SessionSpan),
) -> Ruling {
    if !call.asks_each_time()
        && let Some(project) = call.project
        && let Some(grant) = state.grants.cover_either((actor.id, of), (project.key, call.device), asked, now)
    {
        return Ruling::Allow { actor: actor.id, via: Authority::Grant(grant) };
    }
    let question = Question { asker: state.registry.asker(of), path: call.path.to_owned() };
    match unheard(state, (actor, of), &question, now) {
        // nobody would hear the question, so what the run did is taken back all the same; a refusal was heard, and holds
        Some(_) if takes_back && !state.refusals.is_refused(&question) => Ruling::Allow { actor: actor.id, via: Authority::Policy },
        Some(why) => Ruling::Refuse { actor: Some(actor.id), why },
        None => hold(state, call, (question, actor.id, effects, asked), now, wait),
    }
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

/// Opens an approval for the call of `actor`, which asks `question`, counting as `effects`, of which `asked` asked.
fn hold(
    state: &mut State,
    call: &Call<'_>,
    (question, actor, effects, asked): (Question, ActorId, Effects, Effects),
    now: SessionTime,
    wait: SessionSpan,
) -> Ruling {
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
    let cut = u32::try_from(whole.len() - args.len() + unnamed).unwrap_or(u32::MAX);
    let device = role.clone().map_or(DeviceMatchOwned::App, DeviceMatchOwned::Role);
    let approval = ApprovalOwned {
        id: ApprovalId(0),
        actor,
        path,
        args: MaxLen::new(args).expect("clipped to APPROVAL_ARGS_MAX"),
        args_hidden: call.args.hidden().saturating_add(Bytes::new(cut)),
        effects,
        role,
        device: key.and_then(fit).map(DeviceKeyOwned),
        session: call.project.map(|project| project.key.session),
        project: call.project.map(|project| shown_name(project.name)).unwrap_or_default(),
        asked: now,
        expires,
        state: ApprovalStateOwned::Pending,
        grants: (!call.asks_each_time()).then_some(asked),
        instructions,
        once: call.once,
    };
    let opening = Opening {
        approval,
        connection: call.connection,
        project: call.project.map(|project| project.key),
        device,
        key: key.map(str::to_owned),
        asked,
        question,
    };
    match state.approvals.open(opening, now) {
        Some((approval, waiter)) => Ruling::Held { actor, approval, expires, waiter },
        None => refuse(Refusal::Overloaded),
    }
}

/// The name of a project, as an approval or a grant shows it.
pub(crate) fn shown_name(name: &str) -> MaxLen<String, SESSION_NAME_MAX> {
    MaxLen::new(clipped(name, SESSION_NAME_MAX)).expect("clipped to SESSION_NAME_MAX")
}

/// `text` cut at a character boundary to at most `max` bytes.
pub fn clipped(text: &str, max: usize) -> String {
    head(text, max).to_owned()
}

/// The start of `text`, at most `max` bytes, cut at a character boundary.
pub fn head(text: &str, max: usize) -> &str {
    text.get(..text.floor_char_boundary(max)).unwrap_or_default()
}
