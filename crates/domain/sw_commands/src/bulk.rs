//! `capture.samples`: many samples as a stream of blocks (SCR-1).

use crate::process::Process;
use std::sync::Arc;
use sw_capture_api::{CaptureError, SampleBlockOwned, SamplesSpec};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ItemStream};

/// What these commands answer.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// The samples `spec` asks for, read as the caller takes them.
pub(crate) fn samples(_process: &Arc<Process>, _cx: &CallContext, _spec: SamplesSpec) -> Reply<ItemStream<SampleBlockOwned>> {
    // TODO(SCR-1): the blocks
    Err(Error::unimplemented("capture.samples").into())
}
