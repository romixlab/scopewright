//! `session.history`: the caller's entries taken back and done again, and the feed of what changed.

#[cfg(feature = "std")]
#[expect(unused_imports, reason = "ww_trait finds the stream's item type by this import")]
use crate::Change;
use crate::{Revision, SessionError};
use sw_api_types::{ACTOR_NAME_MAX, ActorId, EntryRef, WallTime};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Entry;

/// Most steps one page of `session.history.steps` lists.
pub const STEPS_PAGE_MAX: usize = 50;
/// Longest text of what a step did, in bytes; a longer one is cut.
pub const STEP_DID_MAX: usize = 256;

/// One step of the project's history: a change that somebody made.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepInfo<'i> {
    /// Its entry, which `go_to` and `revert` take.
    pub entry: EntryRef,
    /// What it did, as an order: `remove efficiency-85C`. It may hold names from outside.
    pub did: MaxLen<&'i str, STEP_DID_MAX>,
    /// Who made it.
    pub by: ActorId,
    /// That actor's name; `None` when the project does not know it.
    pub by_name: Option<MaxLen<&'i str, ACTOR_NAME_MAX>>,
    /// When.
    pub at: WallTime,
    /// Whether the change is in force; one that is not was undone or reverted.
    pub is_in_force: bool,
    /// Whether the caller's own changes end here: an undo takes this one back.
    pub is_here: bool,
    /// Whether `go_to` takes it.
    pub can_go: bool,
    /// Why the caller's undo or redo leaves it as it is; `None` for a step that one of them turns.
    pub stays: Option<StepStays>,
}

/// Why undo and redo of the caller leave a step as it is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum StepStays {
    /// Another actor made it. `revert` takes it back.
    NotYours,
    /// It is of a kind that the person's setting `undo.step_over` lists.
    SteppedOver,
    /// What it needs was deleted for good, as a file removed from the project.
    DataGone,
    /// It was taken back, and a redo does not reach it: the caller changed something since, or it was reverted.
    NoRedo,
    /// Nothing takes back what it did: it deleted data for good.
    Final,
}

/// One page of the project's history.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StepPage<'i> {
    /// The steps, the newest first, at most [STEPS_PAGE_MAX].
    pub steps: MaxLen<RefVec<'i, StepInfo<'i>>, STEPS_PAGE_MAX>,
    /// How many older ones there are.
    pub left_out: Count<Entry, u64>,
    /// What `before` takes for them; `None` after the oldest.
    pub next: Option<EntryRef>,
}

/// How far `go_to` came.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct WentTo {
    /// How many changes it took back or did again; 0 when the project was at the step already.
    pub steps: Count<Entry, u32>,
    /// Why it stopped before the step; `None` when it came there.
    pub stopped: Option<StepStop>,
}

/// Why `go_to` stopped on its way.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum StepStop {
    /// A later change of the same stands in the way of the next one.
    ChangedSince {
        /// That change, which `revert` takes back.
        entry: EntryRef,
    },
    /// What the next one needs was deleted for good.
    DataGone,
}

/// What changed in the caller's session, and the entries taken back.
#[ww_trait(local = "History")]
pub trait HistoryApi {
    /// Undoes the caller's own last entry: a comment, marker, edit, delete or revert. For the person it steps over the
    /// kinds that their setting `undo.step_over` lists, and leaves those changes as they are.
    #[effect(edit)]
    fn undo() -> Result<(), SessionError>;

    /// Redoes the caller's own last undone entry, with the same kinds stepped over.
    #[effect(edit)]
    fn redo() -> Result<(), SessionError>;

    /// Reverts an entry of any actor. The id of a comment or marker stands for the entry that last changed it, or that
    /// deleted it.
    #[effect(edit)]
    fn revert(entry: EntryRef) -> Result<(), SessionError>;

    /// The steps of the project's history, of every actor, the newest first: what each did, who made it and when, whether it is
    /// in force, and why the caller's undo leaves it. `before` is the `next` of the page before. Undos and redos are no
    /// steps, nor is what the app records.
    #[effect(read)]
    fn steps(before: Option<EntryRef>) -> Result<StepPage<'i>, SessionError>;

    /// Goes to the step `step` of the caller: undoes the caller's own later changes, or redoes the undone ones up to it, one
    /// after another. `None` undoes all of them. Changes of others stay. It takes the steps whose `can_go` is true, and says in
    /// its answer why it stopped on the way.
    #[effect(edit)]
    fn go_to(step: Option<EntryRef>) -> Result<WentTo, SessionError>;

    /// The session's changes after `after`, or from now on, each a [Change]: what changed, never the data.
    #[effect(read)]
    #[stream(Change, reliable)]
    fn changes(after: Option<Revision>) -> Result<(), SessionError>;
}

/// `History`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{History, HistoryDyn};
