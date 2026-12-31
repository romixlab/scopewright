//! Types every area of the Scopewright command API shares.
//!
//! Ids, the session's time axis, targets, the shared view, actors, policies, grants, approvals and the errors
//! several areas return. Every type is a wire_weaver type: `no_std`, with a borrowed form and an owned one (the
//! `std` feature). Every list and text has a named `_MAX` limit.
//!
//! The ids of tapes, tracks, items, entries and actors are eventfull's own, re-exported here.
#![cfg_attr(not(feature = "std"), no_std)]

mod actors;
mod area;
mod data;
mod errors;
mod field;
mod ids;
mod kept;
mod newer;
mod picture;
mod session;
mod spectrum;
mod text;
mod time;
mod view;

pub use actors::*;
pub use area::*;
pub use data::*;
pub use errors::*;
/// The crate of the shared ids: a local trait's generated code names them by this path.
pub use eventfull_core;
pub use eventfull_core::{ActorId, ActorKind, EntryRef, ItemRef, MarkerKind, ProjectId, RunId, ThreadState, TrackId};
pub use field::*;
pub use ids::*;
pub use kept::*;
pub use newer::*;
pub use picture::*;
pub use session::*;
pub use spectrum::*;
pub use text::is_hidden;
pub use time::*;
pub use view::*;
pub use ww_self::Effects;
/// The crate of the session's time and counts: callers build [SessionTime] and the counted values with it.
pub use ww_si;

/// The version of the shared types' contract, the number of its snapshot `schema/v{VERSION}.json`.
pub const VERSION: u32 = 9;
