//! `session.logic.stream`: the channels of an analyzer recorded until they are stopped (LA-2).

use crate::host::LogicHost;
use sw_api_types::SourceRefOwned;
use sw_session_api::{JobId, SessionError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_logic_analyzer::StreamConfigOwned;

/// Streams the channels `config` names of the analyzer `source`, for the caller of `cx`: the job, once the stream is open.
///
/// # Errors
///
/// Always in this version: it does not stream.
pub async fn stream<H: LogicHost>(
    _process: &H,
    _cx: &CallContext,
    _source: SourceRefOwned,
    _config: StreamConfigOwned,
) -> Result<JobId, CallError<SessionError>> {
    // TODO(LA-2): the counted stream `LogicStream::data` onto the lane of the channels, a lost chunk a gap
    Err(Error::unimplemented("this version does not stream logic lines: capture them").into())
}
