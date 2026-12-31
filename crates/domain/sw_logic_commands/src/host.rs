//! What the commands on logic analyzers need of the app that serves them.

use crate::in_use::InUse;
use std::sync::Arc;
use sw_calls::Who;
use sw_recording::{RecordHost, RecordedSession};
use sw_session::{Editor, ItemError, Tapes};
use sw_session_api::SessionError;
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_si::Bytes;

/// A session that takes captures.
pub trait LogicSession: RecordedSession {
    /// The caller of `cx`, whose edits may come after it left.
    ///
    /// # Errors
    ///
    /// When the session does not know the caller.
    fn who(&self, cx: &CallContext) -> Result<Who, Error>;

    /// Runs `edit` as `who`. The entry it makes is not noted yet.
    ///
    /// # Errors
    ///
    /// What `edit` was refused for.
    fn edit_as<T>(&self, who: &Who, edit: impl FnOnce(&mut Tapes, Editor<'_>) -> Result<T, ItemError>) -> Result<T, ItemError>;

    /// Makes room for `bytes` more in its store: moves it to disk where they do not fit the memory.
    ///
    /// # Errors
    ///
    /// [SessionError::NoRoom] when they do not fit and there is no disk.
    fn make_room(self: &Arc<Self>, bytes: Bytes<u64>) -> BoxFuture<'_, Result<(), CallError<SessionError>>>;

    /// The bytes free on the disk it writes to; `None` where it writes to none that says so.
    fn free(&self) -> Option<Bytes<u64>>;
}

/// What the commands on logic analyzers need of the app that serves them.
pub trait LogicHost: RecordHost<Session: LogicSession> {
    /// The analyzers that take a capture now.
    fn analyzers_in_use(&self) -> &InUse;
}
