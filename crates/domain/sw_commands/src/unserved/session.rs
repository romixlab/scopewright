//! `session`, every command refused as not served yet.

use super::Unserved;
use sw_api_types::eventfull_core;
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ItemStream};
use wire_weaver::stream::{Cursor, Positioned};

impl sw_session_api::Session for Unserved {
    async fn list(&self, _cx: &CallContext) -> Result<wire_weaver::shrink_wrap::MaxLen<Vec<sw_session_api::SessionInfoOwned>, 16>, Error> {
        Err(Error::unimplemented("session.list").into())
    }

    async fn current(
        &self,
        _cx: &CallContext,
    ) -> Result<sw_session_api::SessionInfoOwned, wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.current").into())
    }

    async fn attach(
        &self,
        _cx: &CallContext,
        _session: sw_api_types::SessionId,
    ) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.attach").into())
    }

    async fn new(
        &self,
        _cx: &CallContext,
        _name: wire_weaver::shrink_wrap::MaxLen<String, 64>,
    ) -> Result<sw_api_types::SessionId, wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.new").into())
    }

    async fn open(
        &self,
        _cx: &CallContext,
        _path: sw_session_api::ProjectPathOwned,
    ) -> Result<sw_api_types::SessionId, wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.open").into())
    }

    async fn save(&self, _cx: &CallContext) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.save").into())
    }

    async fn save_as(
        &self,
        _cx: &CallContext,
        _path: sw_session_api::ProjectPathOwned,
    ) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.save_as").into())
    }

    async fn close(&self, _cx: &CallContext) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.close").into())
    }

    async fn discard_and_close(&self, _cx: &CallContext) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.discard_and_close").into())
    }

    async fn tapes(
        &self,
        _cx: &CallContext,
    ) -> Result<
        wire_weaver::shrink_wrap::MaxLen<Vec<sw_session_api::TapeInfoOwned>, 64>,
        wire_weaver::call::CallError<sw_session_api::SessionError>,
    > {
        Err(Error::unimplemented("session.tapes").into())
    }

    async fn rename_tape(
        &self,
        _cx: &CallContext,
        _tape: eventfull_core::RunId,
        _name: wire_weaver::shrink_wrap::MaxLen<String, 64>,
    ) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.rename_tape").into())
    }

    async fn remove_tape(
        &self,
        _cx: &CallContext,
        _tape: eventfull_core::RunId,
    ) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.remove_tape").into())
    }

    async fn sources(
        &self,
        _cx: &CallContext,
    ) -> Result<
        wire_weaver::shrink_wrap::MaxLen<Vec<sw_session_api::SourceInfoOwned>, 256>,
        wire_weaver::call::CallError<sw_session_api::SessionError>,
    > {
        Err(Error::unimplemented("session.sources").into())
    }

    async fn attach_decoder(
        &self,
        _cx: &CallContext,
        _decoder: wire_weaver::shrink_wrap::MaxLen<String, 64>,
        _inputs: wire_weaver::shrink_wrap::MaxLen<Vec<sw_api_types::SourceRefOwned>, 8>,
        _params: sw_session_api::DecoderParamsOwned,
    ) -> Result<sw_session_api::Attached, wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.attach_decoder").into())
    }

    async fn detach_decoder(
        &self,
        _cx: &CallContext,
        _attachment: sw_session_api::AttachmentId,
    ) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.detach_decoder").into())
    }

    async fn comment(
        &self,
        _cx: &CallContext,
        _target: sw_api_types::TargetOwned,
        _text: wire_weaver::shrink_wrap::MaxLen<String, 4096>,
        _tags: wire_weaver::shrink_wrap::MaxLen<Vec<wire_weaver::shrink_wrap::MaxLen<String, 32>>, 8>,
    ) -> Result<eventfull_core::EntryRef, wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.comment").into())
    }

    async fn edit_items(
        &self,
        _cx: &CallContext,
        _entries: wire_weaver::shrink_wrap::MaxLen<Vec<eventfull_core::EntryRef>, 64>,
        _text: wire_weaver::shrink_wrap::MaxLen<String, 4096>,
    ) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.edit_items").into())
    }

    async fn delete_items(
        &self,
        _cx: &CallContext,
        _entries: wire_weaver::shrink_wrap::MaxLen<Vec<eventfull_core::EntryRef>, 64>,
    ) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.delete_items").into())
    }

    async fn undo(&self, _cx: &CallContext) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.undo").into())
    }

    async fn redo(&self, _cx: &CallContext) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.redo").into())
    }

    async fn revert(
        &self,
        _cx: &CallContext,
        _entry: eventfull_core::EntryRef,
    ) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.revert").into())
    }

    async fn jobs(
        &self,
        _cx: &CallContext,
    ) -> Result<
        wire_weaver::shrink_wrap::MaxLen<Vec<sw_session_api::JobInfoOwned>, 32>,
        wire_weaver::call::CallError<sw_session_api::SessionError>,
    > {
        Err(Error::unimplemented("session.jobs").into())
    }

    async fn job(
        &self,
        _cx: &CallContext,
        _job: sw_session_api::JobId,
    ) -> Result<sw_session_api::JobInfoOwned, wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.job").into())
    }

    async fn cancel_job(
        &self,
        _cx: &CallContext,
        _job: sw_session_api::JobId,
    ) -> Result<(), wire_weaver::call::CallError<sw_session_api::SessionError>> {
        Err(Error::unimplemented("session.cancel_job").into())
    }

    // TODO(AI-10): stream the session's changes from sw_session.
    async fn changes(
        &self,
        _cx: &CallContext,
        _after: Option<sw_session_api::Revision>,
    ) -> Result<Result<((), ItemStream<Positioned<sw_session_api::Change>>), sw_session_api::SessionError>, Error> {
        Err(Error::unimplemented("session.changes"))
    }

    async fn changes_resume(&self, _cx: &CallContext, _cursor: Cursor) -> Result<ItemStream<Positioned<sw_session_api::Change>>, Error> {
        Err(Error::unimplemented("session.changes_resume"))
    }
}
