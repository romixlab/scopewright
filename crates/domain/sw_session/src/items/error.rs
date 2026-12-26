//! Why a comment, a marker or an edit was not made.

use sw_api_types::eventfull_core::Refusal;
use sw_api_types::{EntryRef, LookupError};
use sw_capture::eventfull_store::{CallMadeError, Refused, StoreError};

/// A comment or marker could not be put, changed or taken back.
#[derive(Debug)]
pub enum ItemError {
    /// The target or an item names nothing.
    Lookup(LookupError),
    /// The caller named a target, items or a text the call cannot take.
    Argument(ArgumentError),
    /// A comment thread refused the post or the change.
    Thread(ThreadError),
    /// The entry cannot be taken back.
    TakeBack(TakeBackError),
    /// The recording's clock is not the one the place was read on, so the entry is not saved.
    Clock(ClockChanged),
    /// The project has no id left for a new item.
    ItemIds,
    /// Something else lies at the path a script would get.
    PathTaken,
    /// The item does not encode.
    Encode(ww_api::shrink_wrap::Error),
    /// The project refused the entry, or a tape could not be read.
    Store(StoreError),
    /// The tapes refused the change.
    Tape(crate::TapeError),
}

/// Why a place on a recording's clock cannot be kept: it would mean another time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockChanged {
    /// The project holds no such clock any more.
    Gone,
    /// The recording was taken again and its clock counts otherwise.
    DefinedAgain,
}

impl core::fmt::Display for ClockChanged {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Gone => "not saved: the recording this place is on is no longer in the project",
            Self::DefinedAgain => "not saved: this recording was taken again and its time counts otherwise now. Pick the place again",
        })
    }
}

/// A caller named a target, items or a text a call cannot take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentError {
    /// A kind of target this version does not know.
    UnknownTarget,
    /// The target's range ends before it starts.
    BackwardRange,
    /// The caller named no item.
    NoItems,
    /// The text is longer than a marker's name may be.
    NameTooLong,
}

impl core::fmt::Display for ArgumentError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::UnknownTarget => "a kind of target this version does not know",
            Self::BackwardRange => "the range ends before it starts",
            Self::NoItems => "no item is named",
            Self::NameTooLong => "the text is too long for a marker's name",
        })
    }
}

/// A comment thread refused a post or a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadError {
    /// A reply has no tags: its thread's first comment has them.
    TagsOnReply,
    /// The comment changed since the version read.
    Conflict,
    /// The thread is on every target named already.
    Unchanged,
    /// A thread is on at most `ANCHORS_MAX` targets.
    TooManyTargets,
    /// The thread has no target at the index.
    NoTarget,
}

impl core::fmt::Display for ThreadError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::TagsOnReply => "a reply has no tags",
            Self::Conflict => "the comment changed since it was read",
            Self::Unchanged => "the thread is on every target named already",
            Self::TooManyTargets => "a thread is on at most 64 targets",
            Self::NoTarget => "the thread has no target at that index",
        })
    }
}

/// An entry could not be undone, redone or reverted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeBackError {
    /// Nothing to undo or redo.
    Nothing,
    /// A later entry changed the same: that one is taken back first.
    ChangedSince {
        /// That entry; `None` when the project changed since the edit was planned, with no entry to name.
        by: Option<EntryRef>,
    },
    /// The entry is taken back already.
    NotInForce,
}

impl core::fmt::Display for TakeBackError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Nothing => "nothing to undo or redo",
            Self::ChangedSince { .. } => "a later entry changed the same: revert it first",
            Self::NotInForce => "the entry is taken back already",
        })
    }
}

impl core::fmt::Display for ItemError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Lookup(lookup) => lookup.fmt(f),
            Self::Argument(error) => error.fmt(f),
            Self::Thread(error) => error.fmt(f),
            Self::TakeBack(error) => error.fmt(f),
            Self::Clock(error) => error.fmt(f),
            Self::ItemIds => f.write_str("the project has no id left for a new item"),
            Self::PathTaken => f.write_str("something else has this name"),
            Self::Encode(_) => f.write_str("the item does not encode"),
            Self::Store(_) => f.write_str("the project refused"),
            Self::Tape(error) => error.fmt(f),
        }
    }
}

impl core::error::Error for ItemError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Encode(e) => Some(e),
            Self::Store(e) => Some(e),
            Self::Tape(e) => Some(e),
            _ => None,
        }
    }
}

impl From<CallMadeError<Self>> for ItemError {
    fn from(error: CallMadeError<Self>) -> Self {
        match error {
            CallMadeError::Maker(error) => error,
            CallMadeError::Store(StoreError::Project(Refusal::ChangedSince { by, .. })) => {
                Self::TakeBack(TakeBackError::ChangedSince { by: Some(by) })
            }
            CallMadeError::Store(StoreError::Project(Refusal::NotUndoable { .. })) => Self::TakeBack(TakeBackError::NotInForce),
            CallMadeError::Store(StoreError::Project(Refusal::Missing(_))) => Self::Lookup(LookupError::UnknownEntry),
            CallMadeError::Store(StoreError::Refused(Refused::NoClock { .. })) => Self::Clock(ClockChanged::Gone),
            CallMadeError::Store(StoreError::Refused(Refused::ClockDefinedAgain { .. })) => Self::Clock(ClockChanged::DefinedAgain),
            CallMadeError::Store(error) => Self::Store(error),
        }
    }
}
