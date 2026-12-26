//! `session.history`: the caller's entries taken back and done again, and the feed of what changed.

#[cfg(feature = "std")]
#[expect(unused_imports, reason = "ww_trait finds the stream's item type by this import")]
use crate::Change;
use crate::{Revision, SessionError};
use sw_api_types::EntryRef;
use ww_api::prelude::*;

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

    /// The session's changes after `after`, or from now on, each a [Change]: what changed, never the data.
    #[effect(read)]
    #[stream(Change, reliable)]
    fn changes(after: Option<Revision>) -> Result<(), SessionError>;
}

/// `History`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{History, HistoryDyn};
