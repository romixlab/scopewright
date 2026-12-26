//! Actors, the acts they leave, and the policies, grants and approvals that decide what they may do.

use ww_api::prelude::*;

use eventfull_core::{ActorId, ActorKind};
use ww_self::Effects;

use crate::ids::{DeviceKey, Role, SESSION_NAME_MAX, SessionId};
#[cfg(feature = "std")]
use crate::ids::{DeviceKeyOwned, RoleOwned};
#[cfg(feature = "std")]
use crate::kept::KeepsOwned;
use crate::kept::{Keeps, PC_MAX};
use crate::time::{SessionTime, TimeRange};
use ww_si::Bytes;

/// Longest actor name, in bytes.
pub const ACTOR_NAME_MAX: usize = 128;
/// Longest client name and version of an agent, in bytes.
pub const CLIENT_MAX: usize = 64;
/// Longest path of a command, in bytes: "devices.pw0.plug.vbus_cycle".
pub const PATH_MAX: usize = 256;
/// Longest JSON text of a command's arguments an act keeps, in bytes.
pub const ARGS_TEXT_MAX: usize = 1024;
/// Longest JSON text of a command's arguments an approval shows, in bytes: as much as one MCP message carries.
pub const APPROVAL_ARGS_MAX: usize = 1_048_576;
/// Longest sentence an approval says of its call, in bytes.
pub const SAYS_MAX: usize = 2048;
/// Longest reason text, in bytes.
pub const REASON_MAX: usize = 256;

/// Most files one approval names in `instructions`.
pub const INSTRUCTION_FILES_MAX: usize = 32;
/// Longest whole path of such a file, in bytes.
pub const INSTRUCTION_PATH_MAX: usize = 1024;

/// How an actor reaches the session.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Face {
    /// The app's own windows.
    Ui,
    /// An MCP session.
    Mcp,
    /// A script.
    Script,
    /// A remote client over a network.
    Remote,
    /// A program on this PC that calls the command API itself (SCR-3).
    Program,
}

/// An actor known to the process.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ActorInfo<'i> {
    /// The actor's id, a hash of its name.
    pub id: ActorId,
    /// The name, unique per process: "roman", "claude-code#2".
    pub name: MaxLen<&'i str, ACTOR_NAME_MAX>,
    /// Person, agent or tool; a script is a tool.
    pub kind: ActorKind,
    /// How it reaches the session.
    pub face: Face,
    /// The MCP client's name and version.
    pub client: Option<MaxLen<&'i str, CLIENT_MAX>>,
    /// When it arrived.
    pub since: SessionTime,
    /// The stop switch is on for this actor.
    pub stopped: bool,
    /// The person silenced it: a call of it that would ask is refused without a question.
    pub silenced: bool,
}

/// What allowed an act.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Authority {
    /// The policy allowed it.
    Policy,
    /// A grant allowed it.
    Grant(GrantId),
    /// A person approved it.
    Approval(ApprovalId),
}

/// How an act ended.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum Outcome<'i> {
    /// It succeeded.
    Ok,
    /// It failed with this error.
    Failed {
        /// The error's text.
        error: MaxLen<&'i str, REASON_MAX>,
    },
    /// The gate refused it.
    Denied,
    /// The caller cancelled it.
    Cancelled,
    /// It ran out of time.
    TimedOut,
}

/// One act on hardware, as the Who track keeps it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ActView<'i> {
    /// From the call's start to its answer.
    pub span: TimeRange,
    /// Who called.
    pub actor: ActorId,
    /// Who approved, when a person did.
    pub approver: Option<ActorId>,
    /// What allowed it.
    pub via: Authority,
    /// The device's role.
    pub role: Option<Role<'i>>,
    /// The command's path.
    pub path: MaxLen<&'i str, PATH_MAX>,
    /// The JSON text of the arguments, cut at [ARGS_TEXT_MAX].
    pub args: MaxLen<&'i str, ARGS_TEXT_MAX>,
    /// The command's effects.
    pub effects: Effects,
    /// How it ended.
    pub outcome: Outcome<'i>,
}

/// Most rules a policy holds, the built-in default included.
pub const POLICY_RULES_MAX: usize = 64;
/// Most open approvals one actor may have; one more call is refused as overloaded.
pub const APPROVALS_OPEN_MAX: usize = 4;

/// What a rule decides for a call; Refuse wins over Ask, Ask over Allow.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Decision {
    /// The call runs.
    Allow,
    /// A person is asked first.
    Ask,
    /// The call is refused.
    Refuse,
}

/// Which actors a rule matches.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum ActorMatch {
    /// Every actor.
    Any,
    /// Every actor of a kind.
    Kind(ActorKind),
    /// One actor.
    One(ActorId),
}

/// Which commands a rule or grant matches by the device they reach.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum DeviceMatch<'i> {
    /// Every command.
    Any,
    /// Commands that reach no device.
    App,
    /// Commands that reach the device of this role.
    Role(Role<'i>),
}

/// One rule of a policy.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Rule<'i> {
    /// The actors it matches.
    pub actor: ActorMatch,
    /// The devices it matches.
    pub device: DeviceMatch<'i>,
    /// It matches a call that has any of these effects.
    pub effects: Effects,
    /// What it decides.
    pub decision: Decision,
}

/// The rules that decide calls: the first match per effect, the strictest decision over a call's effects.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Policy<'i> {
    /// The rules in order, at most [POLICY_RULES_MAX], the built-in default last.
    pub rules: MaxLen<RefVec<'i, Rule<'i>>, POLICY_RULES_MAX>,
}

/// A grant, numbered by the session.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct GrantId(pub u32);

/// When a grant ends.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum GrantEnd {
    /// With the session.
    SessionEnd,
    /// After this many calls.
    Calls(u16),
    /// At this time.
    At(SessionTime),
}

/// What a person asks to grant.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct GrantSpec<'i> {
    /// The actor it lets act.
    pub actor: ActorId,
    /// The devices it covers.
    pub device: DeviceMatch<'i>,
    /// The effects it covers.
    pub effects: Effects,
    /// When it ends.
    pub ends: GrantEnd,
}

/// A grant: turns Ask into Allow for its actor, devices and effects, never Refuse.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Grant<'i> {
    /// Its id.
    pub id: GrantId,
    /// What it covers.
    pub spec: GrantSpec<'i>,
    /// The person who granted it.
    pub by: ActorId,
    /// The hub's key of the device a grant for a role covers: the one the role had. Another device under the same role
    /// is not covered. `None` for a grant that names no role, and for a device not from the hub.
    pub device: Option<DeviceKey<'i>>,
    /// The session whose project it counts in; it ends when that project closes.
    pub session: SessionId,
    /// The name of that project when it was granted.
    pub project: MaxLen<&'i str, SESSION_NAME_MAX>,
}

/// An approval, numbered by the session.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct ApprovalId(pub u32);

/// Where an approval stands.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum ApprovalState<'i> {
    /// Waiting for a person.
    Pending,
    /// A person approved it.
    Approved {
        /// The person.
        by: ActorId,
        /// The grant made with it.
        grant: Option<GrantId>,
    },
    /// A person refused it.
    Refused {
        /// The person.
        by: ActorId,
        /// Why.
        why: MaxLen<&'i str, REASON_MAX>,
    },
    /// Nobody answered in time.
    Expired,
    /// The asking call went away, its project closed, or its role got another device.
    Withdrawn,
}

/// The whole path of a file that programs of agents read as their instructions.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct InstructionFile<'i>(pub MaxLen<&'i str, INSTRUCTION_PATH_MAX>);

/// A call held until a person answers.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Approval<'i> {
    /// Its id.
    pub id: ApprovalId,
    /// Who called.
    pub actor: ActorId,
    /// The command's path.
    pub path: MaxLen<&'i str, PATH_MAX>,
    /// The JSON text of the arguments, at most [APPROVAL_ARGS_MAX]; at most [ARGS_TEXT_MAX] once it is settled.
    pub args: MaxLen<&'i str, APPROVAL_ARGS_MAX>,
    /// How much of the arguments `args` does not show. While it is not 0, the call can only be refused.
    pub args_hidden: Bytes<u32>,
    /// The command's effects.
    pub effects: Effects,
    /// The device's role.
    pub role: Option<Role<'i>>,
    /// The hub's key of the device the call is for; it runs on that one or not at all. `None` for a command that
    /// reaches no device, and for a device not from the hub.
    pub device: Option<DeviceKey<'i>>,
    /// The session the call is for; it runs there or not at all. `None` for a call for no project.
    pub session: Option<SessionId>,
    /// The name of that session's project when the call asked; empty without a session.
    pub project: MaxLen<&'i str, SESSION_NAME_MAX>,
    /// When the call asked.
    pub asked: SessionTime,
    /// When it expires unanswered.
    pub expires: SessionTime,
    /// Where it stands.
    pub state: ApprovalState<'i>,
    /// The effects a grant made with the answer covers on the device, or the app; `None` for a call that asks each time:
    /// no grant covers it, and none can be made with the answer.
    pub grants: Option<Effects>,
    /// The whole paths of the files it writes that programs of agents read as their instructions, `CLAUDE.md` for one: an
    /// agent started in such a folder will follow the file. Such a call asks each time.
    pub instructions: MaxLen<RefVec<'i, InstructionFile<'i>>, INSTRUCTION_FILES_MAX>,
    /// The whole path, links resolved, of the file outside the app's folders that it reads for an agent on another PC, where
    /// that asks. No grant but one kept for reading files covers it. Only a person is told.
    pub reads: Option<MaxLen<&'i str, INSTRUCTION_PATH_MAX>>,
    /// A yes counts for the calls like it that the caller makes later too, until its program ends: it is not asked again.
    pub once: bool,
    /// The other PC the caller's program runs on, or that of the agent that started the script, as the person named it to
    /// start it there; where a script `reads` a file, that of the agent that wrote any of it. `None` for this PC, and for a
    /// script that agents of several PCs wrote.
    pub runs_on: Option<MaxLen<&'i str, PC_MAX>>,
    /// Whether `Answer::Always` can be given to it.
    pub keeps: Keeps<'i>,
    /// What it asks, to stand after the name of who asks: `wants to remove "bench", which you put in: 3 entries`. A name
    /// in it comes from a stranger, so it is in quotes. Empty where the command and its arguments say it all.
    pub says: MaxLen<&'i str, SAYS_MAX>,
}

/// A person's answer to an approval.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum Answer<'i> {
    /// Allow this call only.
    Once,
    /// Allow this call and grant the same until `ends`.
    Grant {
        /// When the grant ends.
        ends: GrantEnd,
    },
    /// Refuse the call.
    Refuse {
        /// Why, shown to the caller.
        why: MaxLen<&'i str, REASON_MAX>,
    },
    /// Allow this call, and from now on every call with the same effects on the same device or the app that an agent of the
    /// same program on the same PC makes, in every project and after a restart, until a person takes it back. Of a call that
    /// `reads` a file it keeps the reading of files of this PC alone, any file.
    Always,
}
