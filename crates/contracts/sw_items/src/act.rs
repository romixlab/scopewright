//! One act on hardware: a span item of a tape's Who track, from the call's start to its answer.
//!
//! The payload is an [Act] in shrink_wrap bytes. It holds its span too, so an act read alone, without the item's
//! times, is whole. The command API's `ActView` carries the same facts on the design line; the session converts
//! between the two, so the API changes freely while what a tape stored stays readable.

use eventfull_core::ActorId;
use ww_api::prelude::*;
use ww_si::Nanos;

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::Act`.
pub const ACT_PATH: &str = "Act";
/// The label of every Who track; each actor's track adds its name as the dimension [ACTOR_DIMENSION].
pub const WHO_LABEL: &str = "Who";
/// The dimension that tells one actor's Who track from another's: the actor's name.
pub const ACTOR_DIMENSION: &str = "actor";

/// Longest role of the device acted on, in bytes.
pub const ROLE_MAX: usize = 32;
/// Longest path of a command, in bytes: "devices.PW-1.plug.vbus_cycle".
pub const PATH_MAX: usize = 256;
/// Longest JSON text of a command's arguments, in bytes.
pub const ARGS_TEXT_MAX: usize = 1024;
/// Longest error text of a failed act, in bytes.
pub const ERROR_TEXT_MAX: usize = 256;

/// One act on hardware, as a tape's Who track stores it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Act<'i> {
    /// When the call started, from the session's zero.
    pub start: Nanos<i64>,
    /// When it was answered, from the session's zero; never before `start`.
    pub end: Nanos<i64>,
    /// Who called.
    pub actor: ActorId,
    /// Who approved, when a person did.
    pub approver: Option<ActorId>,
    /// What allowed it.
    pub via: Authority,
    /// The role of the device acted on.
    pub role: Option<MaxLen<&'i str, ROLE_MAX>>,
    /// The command's path.
    pub path: MaxLen<&'i str, PATH_MAX>,
    /// The JSON text of the arguments, cut at [ARGS_TEXT_MAX].
    pub args: MaxLen<&'i str, ARGS_TEXT_MAX>,
    /// The command's effects.
    pub effects: Effects,
    /// How it ended.
    pub outcome: Outcome<'i>,
}

/// What allowed an act.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Authority {
    /// The policy allowed it.
    Policy,
    /// A grant allowed it.
    Grant(GrantNumber),
    /// A person approved it.
    Approval(ApprovalNumber),
}

/// A grant, by the number the session gave it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct GrantNumber(pub u32);

/// An approval, by the number the session gave it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct ApprovalNumber(pub u32);

/// The effects a command declares: the bits of wire_weaver's `ww_self::Effects` (read, edit, persist, destructive,
/// permanent, outbound, actuate, reset, from bit 0 up).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct Effects(pub UNib32);

/// How an act ended.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum Outcome<'i> {
    /// It succeeded.
    Ok,
    /// It failed with this error.
    Failed {
        /// The error's text.
        error: MaxLen<&'i str, ERROR_TEXT_MAX>,
    },
    /// The gate refused it.
    Denied,
    /// The caller cancelled it.
    Cancelled,
    /// It ran out of time.
    TimedOut,
}
