//! The shared view: selection, cursors, visible range, markers and pointers, the same for a person and an agent.
//!
//! [ViewApi] is the `view` area of the command API root (`sw_api`). `sw_session` holds the view and does the work.
//! View changes are transient: not logged, not undone, not saved except the layout's view settings.
#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "std")]
use sw_api_types::TargetOwned;
use sw_api_types::{
    ActorId, ApprovalId, CursorId, EntryRef, LimitError, LookupError, Selection, SessionTime, TRACKS_SHOWN_MAX, Target, TimeRange,
    TrackRef, ViewState,
};
use ww_api::prelude::*;

/// Most actors the presence stream lists.
pub const PRESENCE_MAX: usize = 32;
/// Longest marker name, in bytes.
pub const MARKER_NAME_MAX: usize = 64;
/// Longest pointer note, in bytes.
pub const NOTE_MAX: usize = 128;
/// Longest text of what an actor runs, in bytes.
pub const ACTIVITY_MAX: usize = 64;
/// Most tracks the view shows; the same as [sw_api_types::TRACKS_SHOWN_MAX].
const TRACKS_MAX: usize = 64;

const _: () = assert!(TRACKS_MAX == TRACKS_SHOWN_MAX, "the view shows as many tracks as a selection holds");

/// Commands on the shared view of the caller's session.
#[ww_trait(local = "View")]
pub trait ViewApi {
    /// The whole view: selection, cursors, visible range, layout and focus.
    #[effect(read)]
    fn get() -> Result<ViewState<'i>, ViewError>;

    /// Replaces the selection.
    #[effect(edit)]
    fn select(selection: Selection<'i>) -> Result<(), ViewError>;

    /// Places a cursor, or removes it with `None`.
    #[effect(edit)]
    fn set_cursor(cursor: CursorId, at: Option<SessionTime>) -> Result<(), ViewError>;

    /// Shows a time range and, when given, these tracks top to bottom.
    #[effect(edit)]
    fn show(range: TimeRange, tracks: Option<MaxLen<RefVec<'i, TrackRef>, TRACKS_MAX>>) -> Result<(), ViewError>;

    /// Places a named marker on a target.
    #[effect(edit)]
    fn mark(target: Target<'i>, name: MaxLen<&'i str, MARKER_NAME_MAX>, kind: MarkerKind) -> Result<EntryRef, ViewError>;

    /// Places the caller's own pointer, or removes it with `None`.
    #[effect(edit)]
    fn point(target: Option<Target<'i>>, note: Option<MaxLen<&'i str, NOTE_MAX>>) -> Result<(), ViewError>;

    /// Where every actor points and looks, and what it does; the latest value wins.
    #[effect(read)]
    #[stream(Presence<'i>)]
    fn presence() -> Result<(), ViewError>;
}

/// What a marker marks.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum MarkerKind {
    /// A place to come back to.
    Bookmark,
    /// Something wrong.
    Issue,
    /// Something to look into.
    Question,
}

/// What an actor does now.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum Activity<'i> {
    /// Nothing.
    Idle,
    /// It reads the session.
    Reading,
    /// It waits for a person to answer an approval.
    WaitingApproval(ApprovalId),
    /// It runs a command: its path.
    Running(MaxLen<&'i str, ACTIVITY_MAX>),
}

/// Where one actor points and looks.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PresenceEntry<'i> {
    /// The actor.
    pub actor: ActorId,
    /// Its pointer.
    pub pointer: Option<Target<'i>>,
    /// The time range it looks at.
    pub looking_at: Option<TimeRange>,
    /// What it does.
    pub activity: Activity<'i>,
}

/// Every actor's presence in the session.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Presence<'i> {
    /// One entry per actor, at most [PRESENCE_MAX].
    pub actors: MaxLen<RefVec<'i, PresenceEntry<'i>>, PRESENCE_MAX>,
}

/// Why a view command failed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum ViewError {
    /// {lookup}
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// {limit}
    Limit {
        /// The limit passed.
        limit: LimitError,
    },
    /// Moving the person's view needs "follow this agent" switched on.
    NotFollowed,
}
ww_api::api_error!(ViewError);

/// `View`, the area as an async trait that `sw_commands` implements.
// TODO(P2401#9dec-1901): the generated local trait names exact_units by its own path, not this crate's.
#[cfg(feature = "local")]
use exact_units as _;
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::ViewApi, local_trait = "View");
}
#[cfg(feature = "local")]
pub use local::{View, ViewDyn};
