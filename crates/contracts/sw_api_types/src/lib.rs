//! Types every area of the Scopewright command API shares.
//!
//! Ids, the session's time axis, targets, the shared view, actors, policies, grants, approvals and the errors
//! several areas return. Every type is a wire_weaver type: `no_std`, with a borrowed form and an owned one (the
//! `std` feature). Every list and text has a named `_MAX` limit.
//!
//! The ids of tapes, tracks, items, entries and actors are eventfull's own, re-exported here.
#![cfg_attr(not(feature = "std"), no_std)]

mod actors;
mod errors;
mod ids;
mod time;
mod view;

// Named, not globbed: wire_weaver's model walker follows only named re-exports.
pub use actors::{
    ACTOR_NAME_MAX, APPROVALS_OPEN_MAX, ARGS_TEXT_MAX, ActView, ActorInfo, ActorMatch, Answer, Approval, ApprovalId, ApprovalState,
    Authority, CLIENT_MAX, Decision, DeviceMatch, Face, Grant, GrantEnd, GrantId, GrantSpec, Outcome, PATH_MAX, POLICY_RULES_MAX, Policy,
    REASON_MAX, Rule,
};
#[cfg(feature = "std")]
pub use actors::{
    ActViewOwned, ActorInfoOwned, AnswerOwned, ApprovalOwned, ApprovalStateOwned, DeviceMatchOwned, GrantOwned, GrantSpecOwned,
    OutcomeOwned, PolicyOwned, RuleOwned,
};
pub use errors::{LimitError, LookupError};
pub use eventfull_core::{ActorId, ActorKind, EntryRef, ItemRef, ProjectId, RunId, TrackId};
pub use ids::{
    DEVICE_KEY_MAX, DeviceKey, PRODUCT_MAX, ROLE_MAX, Role, RoleBinding, SOURCE_PATH_MAX, SessionId, SourceRef, TapeId, Target, TrackRef,
    role_is_valid,
};
#[cfg(feature = "std")]
pub use ids::{DeviceKeyOwned, RoleBindingOwned, RoleOwned, SourceRefOwned, TargetOwned};
pub use time::{EndBeforeStart, SessionClock, SessionSpan, SessionTime, SessionZero, TimeRange};
pub use view::{
    CursorId, Cursors, LAYOUT_NAME_MAX, SELECTION_MAX, Selection, TRACKS_SHOWN_MAX, ViewState, VisibleRange, WIDGET_KIND_MAX, WidgetRef,
};
#[cfg(feature = "std")]
pub use view::{SelectionOwned, ViewStateOwned, VisibleRangeOwned, WidgetRefOwned};
pub use ww_self::Effects;

/// The version of the shared types' contract, the number of its snapshot `schema/v{VERSION}.json`.
pub const VERSION: u32 = 1;
