//! `session.can.send_every`, `stop_sending` and `sending`: frames sent again and again (CAN-7).

use crate::host::RecordHost;
use std::sync::Arc;
use sw_actors::ProjectKey;
use sw_api_types::SourceRefOwned;
use sw_session_api::{CanTimerId, CanTimerOwned, SessionError};
use sw_session_host::refused_unbuilt;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_can_bus::FrameOwned;
use ww_si::Millis;

/// What `send_every` is asked for.
pub struct Asked {
    /// The bus, `can[0]`.
    pub bus: SourceRefOwned,
    pub frame: FrameOwned,
    /// The time between two sends.
    pub every: Millis<u32>,
}

/// Sends the frame `asked` for at once and then on its time, for the caller of `cx` in `of`, their project and its
/// session.
///
/// # Errors
///
/// Always: this build has no timers of frames.
// TODO(CAN-7): send on a schedule until stopped, or its caller, project or device goes
pub fn start<H: RecordHost>(
    _process: &Arc<H>,
    _cx: &CallContext,
    _of: &(ProjectKey, Arc<H::Session>),
    _asked: Asked,
) -> Result<CanTimerId, CallError<SessionError>> {
    refused_unbuilt!("session.can.send_every", Some("session.can.send sends a frame once"))
}

/// Stops the frame on the timer `id` of `project`.
///
/// # Errors
///
/// [SessionError::UnknownJob] when the project has none of that number.
pub fn stop<H: RecordHost>(_process: &H, _project: ProjectKey, _id: CanTimerId) -> Result<(), CallError<SessionError>> {
    Err(CallError::Api(SessionError::UnknownJob))
}

/// The frames on a timer in `project`, the oldest first.
pub fn list<H: RecordHost>(_process: &H, _project: ProjectKey) -> Vec<CanTimerOwned> {
    Vec::new()
}
