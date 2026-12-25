//! `session.tapes.extract`: runs moved to a tape of their own as one entry of the caller, which `session.history.undo`
//! takes back (PLAT-8).

use crate::edits::{Args, Made};
use crate::state::Session;
use sw_api_types::{EntryRef, LimitError, LookupError, TAPE_NAME_MAX, TapeId, TrackRef};
use sw_session::{Extracted, ItemError, TapeError};
use sw_session_api::SessionError;
use sw_session_host::calls::invalid;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

impl Made for Extracted {
    fn entry(&self) -> EntryRef {
        self.entry
    }
}

/// Moves the runs of `tracks` to a new tape named `name`, as the caller of `cx`.
pub(crate) fn extract(
    session: &Session,
    cx: &CallContext,
    tracks: &[TrackRef],
    name: Option<MaxLen<String, TAPE_NAME_MAX>>,
) -> Result<TapeId, CallError<SessionError>> {
    if name.as_ref().is_some_and(|name| name.trim().is_empty()) {
        return Err(invalid(1, "a tape name is not blank"));
    }
    let args = Args { targets: 0, text: 1, tags: 1 };
    let made = session.edit(cx, args, |tapes, by| tapes.extract(by, tracks, name), refused)?;
    Ok(made.tape)
}

/// The answer of the `session` area to an extract refused for `error`, where it has one.
fn refused(error: &ItemError) -> Option<SessionError> {
    Some(match error {
        ItemError::Tape(TapeError::PartOfRun) => SessionError::PartOfRun,
        ItemError::Tape(TapeError::Unknown) => SessionError::Lookup { lookup: LookupError::UnknownTrack },
        ItemError::Tape(TapeError::TooMany { max }) => {
            let max = u32::try_from(*max).expect("the limit fits u32");
            SessionError::Limit { limit: LimitError::TooMany { max } }
        }
        _ => return None,
    })
}
