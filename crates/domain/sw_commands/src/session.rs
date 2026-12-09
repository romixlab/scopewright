//! `session`: the one session of the process, its tapes through [sw_session::Tapes], and its jobs.
//!
//! Projects, saving, sources, decoders, comments and the change feed answer `unimplemented` until their features
//! land; each names its feature.

use crate::{Shared, invalid};
use std::sync::Arc;
use sw_api_types::{SessionId, TAPE_NAME_MAX, TapeId, eventfull_core};
use sw_session::{Tape, TapeError};
use sw_session_api::{
    Attached, AttachmentId, Change, DecoderParamsOwned, JOBS_MAX, JobId, JobInfoOwned, ProjectPathOwned, Revision, SESSIONS_MAX,
    SOURCES_MAX, SessionError, SessionInfoOwned, SourceInfoOwned, TAPES_MAX, TapeInfoOwned,
};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};
use wire_weaver::stream::{Cursor, Positioned};
use ww_api::prelude::MaxLen;

/// The id of the process's one session.
// TODO(PLAT-8): a process holds several sessions, one per open project.
pub const SESSION: SessionId = SessionId(1);
/// The name of a session that has no project yet.
pub const UNTITLED: &str = "untitled";

const _: () = assert!(sw_session::TAPES_MAX <= TAPES_MAX, "every tape of the session fits in `session.tapes`");

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The `session` area, as [Commands](crate::Commands) serves it.
pub struct SessionArea<'a> {
    shared: &'a Arc<Shared>,
}

impl<'a> SessionArea<'a> {
    pub(crate) fn new(shared: &'a Arc<Shared>) -> Self {
        Self { shared }
    }

    fn info(&self) -> SessionInfoOwned {
        // TODO(PLAT-8): a saved project's name and path; until then every tape is unsaved.
        SessionInfoOwned {
            id: SESSION,
            name: MaxLen::new(UNTITLED.to_owned()).expect("the name is short"),
            path: None,
            unsaved: !self.shared.tapes().list().is_empty(),
        }
    }
}

/// `tape` as `session.tapes` lists it.
fn tape_info(tape: &Tape) -> TapeInfoOwned {
    TapeInfoOwned {
        tape: tape.id(),
        name: tape_name(tape),
        start: tape.start(),
        end: tape.end(),
    }
}

/// The name of `tape` on the wire.
pub(crate) fn tape_name(tape: &Tape) -> MaxLen<String, TAPE_NAME_MAX> {
    MaxLen::new(tape.name().to_owned()).expect("a tape is named tape-N, or by a name of at most TAPE_NAME_MAX")
}

fn tape_error(error: TapeError) -> CallError<SessionError> {
    match error {
        TapeError::Unknown => CallError::Api(SessionError::Lookup { lookup: sw_api_types::LookupError::UnknownTape }),
        other => Error::internal(other.to_string()).into(),
    }
}

impl sw_session_api::Session for SessionArea<'_> {
    async fn list(&self, _cx: &CallContext) -> Result<MaxLen<Vec<SessionInfoOwned>, SESSIONS_MAX>, Error> {
        Ok(MaxLen::new(vec![self.info()]).expect("one session"))
    }

    async fn current(&self, _cx: &CallContext) -> Reply<SessionInfoOwned> {
        Ok(self.info())
    }

    async fn attach(&self, _cx: &CallContext, session: SessionId) -> Reply<()> {
        // Every connection is on the one session already.
        if session == SESSION {
            Ok(())
        } else {
            Err(invalid(0, "no such session"))
        }
    }

    async fn new(&self, _cx: &CallContext, _name: MaxLen<String, 64>) -> Reply<SessionId> {
        // TODO(PLAT-8): open a second session.
        Err(Error::unimplemented("session.new").into())
    }

    async fn open(&self, _cx: &CallContext, _path: ProjectPathOwned) -> Reply<SessionId> {
        // TODO(PLAT-8): open a project, an agent's path confined to its folders (AI-9).
        Err(Error::unimplemented("session.open").into())
    }

    async fn save(&self, _cx: &CallContext) -> Reply<()> {
        // TODO(PLAT-8): save the project.
        Err(Error::unimplemented("session.save").into())
    }

    async fn save_as(&self, _cx: &CallContext, _path: ProjectPathOwned) -> Reply<()> {
        // TODO(PLAT-8): save the project anew, an agent's path confined to its folders (AI-9).
        Err(Error::unimplemented("session.save_as").into())
    }

    async fn close(&self, _cx: &CallContext) -> Reply<()> {
        // TODO(PLAT-8): close the session, refused while it holds unsaved changes.
        Err(Error::unimplemented("session.close").into())
    }

    async fn discard_and_close(&self, _cx: &CallContext) -> Reply<()> {
        // TODO(PLAT-8): close the session and drop what is unsaved.
        Err(Error::unimplemented("session.discard_and_close").into())
    }

    async fn tapes(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<TapeInfoOwned>, TAPES_MAX>> {
        let tapes = self.shared.tapes().list().iter().map(tape_info).collect();
        Ok(MaxLen::new(tapes).expect("a session holds at most TAPES_MAX tapes"))
    }

    async fn rename_tape(&self, _cx: &CallContext, tape: TapeId, name: MaxLen<String, TAPE_NAME_MAX>) -> Reply<()> {
        if name.trim().is_empty() {
            return Err(invalid(1, "a tape name is not blank"));
        }
        self.shared.tapes().rename(tape, &name).map_err(tape_error)
    }

    async fn remove_tape(&self, _cx: &CallContext, tape: TapeId) -> Reply<()> {
        self.shared.tapes().remove(tape).map_err(tape_error)
    }

    async fn sources(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<SourceInfoOwned>, SOURCES_MAX>> {
        // TODO(TL-1): the device ports the session reaches, and what decoders and tapes make.
        Err(Error::unimplemented("session.sources").into())
    }

    async fn attach_decoder(
        &self,
        _cx: &CallContext,
        _decoder: MaxLen<String, 64>,
        _inputs: MaxLen<Vec<sw_api_types::SourceRefOwned>, 8>,
        _params: DecoderParamsOwned,
    ) -> Reply<Attached> {
        // TODO(DEC-1): attach a decoder through the decoder host.
        Err(Error::unimplemented("session.attach_decoder").into())
    }

    async fn detach_decoder(&self, _cx: &CallContext, _attachment: AttachmentId) -> Reply<()> {
        // TODO(DEC-1): detach a decoder through the decoder host.
        Err(Error::unimplemented("session.detach_decoder").into())
    }

    async fn comment(
        &self,
        _cx: &CallContext,
        _target: sw_api_types::TargetOwned,
        _text: MaxLen<String, 4096>,
        _tags: MaxLen<Vec<MaxLen<String, 32>>, 8>,
    ) -> Reply<eventfull_core::EntryRef> {
        // TODO(PLAT-8): a comment is a user item of the project, written to the eventfull store.
        Err(Error::unimplemented("session.comment").into())
    }

    async fn edit_items(
        &self,
        _cx: &CallContext,
        _entries: MaxLen<Vec<eventfull_core::EntryRef>, 64>,
        _text: MaxLen<String, 4096>,
    ) -> Reply<()> {
        // TODO(PLAT-8): edit the project's user items.
        Err(Error::unimplemented("session.edit_items").into())
    }

    async fn delete_items(&self, _cx: &CallContext, _entries: MaxLen<Vec<eventfull_core::EntryRef>, 64>) -> Reply<()> {
        // TODO(PLAT-8): delete the project's user items.
        Err(Error::unimplemented("session.delete_items").into())
    }

    async fn undo(&self, _cx: &CallContext) -> Reply<()> {
        // TODO(PLAT-8): undo the caller's last entry in the project.
        Err(Error::unimplemented("session.undo").into())
    }

    async fn redo(&self, _cx: &CallContext) -> Reply<()> {
        // TODO(PLAT-8): redo the caller's last undone entry.
        Err(Error::unimplemented("session.redo").into())
    }

    async fn revert(&self, _cx: &CallContext, _entry: eventfull_core::EntryRef) -> Reply<()> {
        // TODO(PLAT-8): revert another actor's entry in the project.
        Err(Error::unimplemented("session.revert").into())
    }

    async fn jobs(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<JobInfoOwned>, JOBS_MAX>> {
        // Only a decoder over stored data starts a job (DEC-1); until then there are none.
        Ok(MaxLen::new(Vec::new()).expect("empty"))
    }

    async fn job(&self, _cx: &CallContext, _job: JobId) -> Reply<JobInfoOwned> {
        Err(CallError::Api(SessionError::UnknownJob))
    }

    async fn cancel_job(&self, _cx: &CallContext, _job: JobId) -> Reply<()> {
        Err(CallError::Api(SessionError::UnknownJob))
    }

    // TODO(AI-10): stream the session's changes from sw_session.
    async fn changes(
        &self,
        _cx: &CallContext,
        _after: Option<Revision>,
    ) -> Result<Result<((), ItemStream<Positioned<Change>>), SessionError>, Error> {
        Err(Error::unimplemented("session.changes"))
    }

    async fn changes_resume(&self, _cx: &CallContext, _cursor: Cursor) -> Result<ItemStream<Positioned<Change>>, Error> {
        Err(Error::unimplemented("session.changes_resume"))
    }
}
