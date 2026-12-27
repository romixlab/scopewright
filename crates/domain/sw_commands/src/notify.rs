//! Notices that a script shows.
// TODO(SCR-13): none of it yet.

use crate::Commands;
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::{ActorId, SessionId};
use sw_session_api::{NOTICE_MAX, SessionError};
use sw_session_host::refused_unbuilt;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// A short notice of an actor for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeOf {
    /// Who says it.
    pub by: ActorId,
    /// The session it is about.
    pub session: SessionId,
    /// One line of plain text.
    pub text: String,
}

/// Shows `text` to the person as said by the caller of `cx`.
pub(crate) fn notify(
    _process: &Arc<Process>,
    _cx: &CallContext,
    _text: &MaxLen<String, NOTICE_MAX>,
) -> Result<(), CallError<SessionError>> {
    refused_unbuilt!("session.notify", Some("`view.point` with a note shows a text at a place."))
}

impl Commands {
    /// The notices since the last call, oldest first.
    #[expect(clippy::unused_self, reason = "TODO(SCR-13): nobody gives one yet")]
    pub const fn take_notices(&self) -> Vec<NoticeOf> {
        Vec::new()
    }
}
