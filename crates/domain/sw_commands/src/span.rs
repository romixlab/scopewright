//! `capture.save_span`: a span of time as a tape of its own (SCR-1).

use crate::process::Process;
use crate::unbuilt::refused_unbuilt;
use std::sync::Arc;
use sw_api_types::TapeRun;
use sw_capture_api::{CaptureError, SpanSpecOwned};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// What these commands answer.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// Copies what lies in `span` onto a tape of its own.
#[expect(clippy::unused_async, reason = "the copy runs off the caller's thread (SCR-1)")]
pub(crate) async fn save(_process: &Arc<Process>, _cx: &CallContext, _span: &SpanSpecOwned) -> Reply<TapeRun> {
    // TODO(SCR-1): the copy, through host::blocking
    refused_unbuilt!(
        "capture.save_span",
        Some("name the span with `view.mark`; `session.tapes.extract` moves whole runs to a tape of their own.")
    )
}
