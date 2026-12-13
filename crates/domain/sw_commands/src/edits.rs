//! The edits of the project's comments and markers (PLAT-8): each made by the caller and noted for the callers that
//! follow the session's changes, and what a refused one answers.

use crate::calls::{connection, invalid, wrong_state};
use crate::shared::Shared;
use sw_api_types::{EntryRef, LookupError};
use sw_session::{Doer, Editor, ItemError, Placed, Tapes};
use sw_session_api::ChangeKind;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// An entry an edit made on the project track, which a revert names.
pub(crate) trait Made {
    /// The entry.
    fn entry(&self) -> EntryRef;
}

impl Made for EntryRef {
    fn entry(&self) -> EntryRef {
        *self
    }
}

impl Made for Placed {
    fn entry(&self) -> EntryRef {
        self.entry
    }
}

impl Shared {
    /// Runs `edit` as the caller of `cx`, and notes the entry it made. `refused` gives the answer of the area to an
    /// error it has a variant for.
    pub(crate) fn edit<T: Made, E>(
        &self,
        cx: &CallContext,
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>,
        refused: impl FnOnce(&ItemError) -> Option<E>,
    ) -> Result<T, CallError<E>> {
        let me = self.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        let doer = Doer { name: me.name.as_str(), kind: me.kind };
        let by = Editor { actor: me.id, doer, now: self.clock.now() };
        let made = edit(&mut self.tapes(), by).map_err(|error| refused(&error).map_or_else(|| answer(&error), CallError::Api))?;
        self.note(ChangeKind::Entry(made.entry()));
        Ok(made)
    }
}

/// What `error` names that is not there, if that is what it says.
pub(crate) fn lookup(error: &ItemError) -> Option<LookupError> {
    match error {
        ItemError::Lookup(lookup) => Some(*lookup),
        _ => None,
    }
}

/// The answer to an edit refused for `error`, for an area that has no variant for it. The target and the items are
/// the first argument of every edit, the text the second, the tags the third.
fn answer<E>(error: &ItemError) -> CallError<E> {
    let reason = error.to_string();
    match error {
        ItemError::UnknownTarget | ItemError::BackwardRange | ItemError::NoItems => invalid(0, &reason),
        ItemError::NameTooLong => invalid(1, &reason),
        ItemError::TagsOnReply => invalid(2, &reason),
        ItemError::TakeBack(_) => wrong_state(&reason),
        ItemError::Lookup(_) | ItemError::ItemIds | ItemError::Encode(_) | ItemError::Store(_) => internal(error).into(),
    }
}

/// An internal error that tells what `error` comes from.
fn internal(error: &ItemError) -> Error {
    let cause = core::error::Error::source(error).map(|cause| format!(": {cause}")).unwrap_or_default();
    Error::internal(format!("{error}{cause}"))
}
