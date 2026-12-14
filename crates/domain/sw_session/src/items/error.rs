//! Why a comment, a marker or an edit was not made.

use sw_api_types::LookupError;
use sw_api_types::eventfull_core::Refusal;
use sw_capture::eventfull_store::{CallMadeError, StoreError};

/// A comment or marker could not be put, changed or taken back.
#[derive(Debug)]
pub enum ItemError {
    /// The target or an item names nothing.
    Lookup(LookupError),
    /// A kind of target this version does not know.
    UnknownTarget,
    /// The target's range ends before it starts.
    BackwardRange,
    /// The caller named no item.
    NoItems,
    /// A reply has no tags: its thread's first comment has them.
    TagsOnReply,
    /// The text is longer than a marker's name may be.
    NameTooLong,
    /// The entry cannot be taken back.
    TakeBack(TakeBackError),
    /// The project has no id left for a new item.
    ItemIds,
    /// The item does not encode.
    Encode(ww_api::shrink_wrap::Error),
    /// The project refused the entry, or a tape could not be read.
    Store(StoreError),
}

/// An entry could not be undone, redone or reverted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeBackError {
    /// Nothing to undo or redo.
    Nothing,
    /// A later entry changed the same items: that one is taken back first.
    ChangedSince,
    /// The entry is taken back already.
    NotInForce,
}

impl core::fmt::Display for TakeBackError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Nothing => "nothing to undo or redo",
            Self::ChangedSince => "a later entry changed the same items: revert it first",
            Self::NotInForce => "the entry is taken back already",
        })
    }
}

impl core::fmt::Display for ItemError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Lookup(lookup) => lookup.fmt(f),
            Self::UnknownTarget => f.write_str("a kind of target this version does not know"),
            Self::BackwardRange => f.write_str("the range ends before it starts"),
            Self::NoItems => f.write_str("no item is named"),
            Self::TagsOnReply => f.write_str("a reply has no tags"),
            Self::NameTooLong => f.write_str("the text is too long for a marker's name"),
            Self::TakeBack(error) => error.fmt(f),
            Self::ItemIds => f.write_str("the project has no id left for a new item"),
            Self::Encode(_) => f.write_str("the item does not encode"),
            Self::Store(_) => f.write_str("the project refused"),
        }
    }
}

impl core::error::Error for ItemError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Encode(e) => Some(e),
            Self::Store(e) => Some(e),
            _ => None,
        }
    }
}

impl From<CallMadeError<Self>> for ItemError {
    fn from(error: CallMadeError<Self>) -> Self {
        match error {
            CallMadeError::Maker(error) => error,
            CallMadeError::Store(StoreError::Project(Refusal::ChangedSince { .. })) => Self::TakeBack(TakeBackError::ChangedSince),
            CallMadeError::Store(StoreError::Project(Refusal::NotUndoable { .. })) => Self::TakeBack(TakeBackError::NotInForce),
            CallMadeError::Store(StoreError::Project(Refusal::Missing(_))) => Self::Lookup(LookupError::UnknownEntry),
            CallMadeError::Store(error) => Self::Store(error),
        }
    }
}
