//! What every area of the API does with a call: who made it, and how a bad argument is refused.

use sw_api_types::LimitError;
use sw_session::TapeError;
use sw_session_api::SessionError;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, CommonCall, Error};
use ww_api::prelude::MaxLen;
use ww_api::ww_error::{CommonErrorOwned, DetailOwned};

/// The extension of a project file, put on a path that has none.
pub const PROJECT_EXTENSION: &str = "wwt";

/// Why a project file cannot be opened or saved in the browser.
pub const NO_FILES: &str = "the session keeps no project file";

/// The connection a call came on, as the actors know it.
pub fn connection(cx: &CallContext) -> sw_actors::Connection {
    sw_actors::Connection(cx.connection.0)
}

/// [invalid_argument] as the answer of a command with errors of its own.
pub fn invalid<E>(arg: u8, reason: &str) -> CallError<E> {
    CallError::Common(invalid_argument(arg, reason))
}

/// The answer to more than `max` of what a command of a session keeps, takes or answers.
pub fn too_many(max: usize) -> CallError<SessionError> {
    let max = u32::try_from(max).unwrap_or(u32::MAX);
    CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } })
}

/// Longest reason of a common error, in bytes.
const REASON_MAX: usize = 64;

/// The call does not fit the session's state, for `reason`, cut to the length a reason takes.
pub fn wrong_state<E>(reason: &str) -> CallError<E> {
    CallError::Common(CommonErrorOwned::WrongState { reason: DetailOwned::Text(detail(reason)) }.into())
}

/// Argument `arg` of the call (from 0) is invalid, for `reason`, cut to the length a reason takes.
pub fn invalid_argument(arg: u8, reason: &str) -> CommonCall {
    let arg = ww_si::Index::new(arg);
    CommonErrorOwned::InvalidArgument { arg, reason: DetailOwned::Text(detail(reason)) }.into()
}

/// `reason` as a common error holds it, cut to the length it takes.
fn detail(reason: &str) -> MaxLen<String, REASON_MAX> {
    MaxLen::new(cut(reason, REASON_MAX).to_owned()).expect("cut to REASON_MAX")
}

/// The start of `text` that fits `max` bytes, whole characters only.
pub fn cut(text: &str, max: usize) -> &str {
    let end = text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|&end| end <= max).last();
    &text[..end.unwrap_or(0)]
}

/// `error` of the tapes as the answer of a command of a session.
pub fn tape_error(error: TapeError) -> CallError<SessionError> {
    match error {
        TapeError::Unknown => CallError::Api(SessionError::Lookup { lookup: sw_api_types::LookupError::UnknownTape }),
        other => Error::internal(other.to_string()).into(),
    }
}
