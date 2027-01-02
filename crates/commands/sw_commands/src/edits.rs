//! The edits of the project's comments and markers (PLAT-8): each made by the caller and noted for the callers that
//! follow the session's changes, and what a refused one answers.

use crate::edits;
use crate::state::Session;
use sw_api_types::LimitError;
use sw_api_types::{ActorId, ActorKind, EntryRef, LookupError};
use sw_calls::Who;
use sw_session::TakeBackError;
use sw_session::{ArgumentError, Doer, Editor, ItemError, Placed, TapeError, Tapes, ThreadError};
use sw_session_api::ChangeKind;
use sw_session_api::{SessionError, TARGETS_MAX};
use sw_session_host::calls::{connection, invalid, wrong_state};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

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

/// Several in a row, of which the newest is meant.
impl Made for Vec<EntryRef> {
    fn entry(&self) -> EntryRef {
        *self.last().expect("an edit that made no entry was refused")
    }
}

/// Where an edit command takes its targets or items, its text and its tags: the argument a refusal names.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Args {
    pub(crate) targets: u8,
    pub(crate) text: u8,
    pub(crate) tags: u8,
}

impl Args {
    /// The targets or items first, the text second, the tags third.
    pub(crate) const FIRST: Self = Self { targets: 0, text: 1, tags: 2 };
}

impl Session {
    /// Runs `edit` as the caller of `cx`, and notes the entry it made. `refused` gives the answer of the area to an
    /// error it has a variant for; another names the argument of `args` it is about.
    pub(crate) fn edit<T: Made, E>(
        &self,
        cx: &CallContext,
        args: Args,
        edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>,
        refused: impl FnOnce(&ItemError) -> Option<E>,
    ) -> Result<T, CallError<E>> {
        let who = self.who(cx)?;
        let made = self.edit_as(&who, edit);
        let made = made.map_err(|error| refused(&error).map_or_else(|| answer(&error, args), CallError::Api))?;
        self.note(ChangeKind::Entry(made.entry()));
        Ok(made)
    }

    /// The caller of `cx`, whose edits may come after it left.
    pub(crate) fn who(&self, cx: &CallContext) -> Result<Who, Error> {
        let me = self.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        Ok(Who { id: me.id, kind: me.kind, name: self.kept_name(me.id) })
    }

    /// The actor `id`, one that may have left.
    pub(crate) fn who_is(&self, id: ActorId) -> Who {
        // one that left counts as a tool, as its acts do
        let kind = self.actors.get(id).map_or(ActorKind::Tool, |info| info.kind);
        Who { id, kind, name: self.kept_name(id) }
    }

    /// Runs `edit` as `who`. The entry it makes is not noted yet.
    pub(crate) fn edit_as<T>(&self, who: &Who, edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>) -> Result<T, ItemError> {
        let doer = Doer { name: &who.name, kind: who.kind };
        let by = Editor { actor: who.id, doer, now: self.clock.now() };
        self.change_tapes(|tapes| edit(tapes, by))
    }
}

/// What `error` names that is not there, if that is what it says.
pub(crate) fn lookup(error: &ItemError) -> Option<LookupError> {
    match error {
        ItemError::Lookup(lookup) => Some(*lookup),
        _ => None,
    }
}

/// The answer to an edit refused for `error`, for an area that has no variant for it, naming its argument of `args`.
pub(crate) fn answer<E>(error: &ItemError, args: Args) -> CallError<E> {
    let reason = error.to_string();
    match error {
        ItemError::Argument(ArgumentError::NameTooLong) => invalid(args.text, &reason),
        ItemError::Argument(_) | ItemError::Lookup(_) | ItemError::Thread(ThreadError::NoTarget) => invalid(args.targets, &reason),
        ItemError::Thread(ThreadError::TagsOnReply) => invalid(args.tags, &reason),
        ItemError::PathTaken | ItemError::Clock(_) | ItemError::TakeBack(_) | ItemError::Thread(_) | ItemError::Tape(TapeError::Moved) => {
            wrong_state(&reason)
        }
        ItemError::ItemIds | ItemError::Encode(_) | ItemError::Store(_) | ItemError::Tape(_) => internal(error).into(),
    }
}

/// An internal error that tells what `error` comes from.
fn internal(error: &ItemError) -> Error {
    let cause = core::error::Error::source(error).map(|cause| format!(": {cause}")).unwrap_or_default();
    Error::internal(format!("{error}{cause}"))
}

/// [SessionArea::edit_at](crate::SessionArea) in `session`, which a comparison routes an edit to.
pub(crate) fn edit_in<T: Made>(
    session: &Session,
    cx: &CallContext,
    args: Args,
    edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>,
) -> Reply<T> {
    session.edit(cx, args, edit, |error| match error {
        ItemError::TakeBack(TakeBackError::Nothing) => Some(SessionError::NothingToUndo),
        ItemError::TakeBack(TakeBackError::ChangedSince { by: Some(entry) }) => Some(SessionError::ChangedSince { entry: *entry }),
        ItemError::Thread(ThreadError::Conflict) => Some(SessionError::Conflict),
        ItemError::Thread(ThreadError::TooManyTargets) => {
            let max = u32::try_from(TARGETS_MAX).expect("the limit fits u32");
            Some(SessionError::Limit { limit: LimitError::TooMany { max } })
        }
        other => edits::lookup(other).map(|lookup| SessionError::Lookup { lookup }),
    })
}
