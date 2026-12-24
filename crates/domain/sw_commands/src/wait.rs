//! `capture.wait_item`: the next item that passes a filter (SCR-1).

use crate::process::Process;
use crate::unbuilt::refused_unbuilt;
use std::sync::Arc;
use sw_capture_api::{CaptureError, WaitSpecOwned, WaitedOwned};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// What these commands answer.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// Waits for the item `wait` asks for.
// spirit-level: allow(near-duplicate-fns) alike with `span::save` only until each has its body (SCR-1)
#[expect(clippy::unused_async, reason = "the wait sleeps until the tracks grow (SCR-1)")]
pub(crate) async fn item(_process: &Arc<Process>, _cx: &CallContext, _wait: &WaitSpecOwned) -> Reply<WaitedOwned> {
    // TODO(SCR-1): the wait
    refused_unbuilt!(
        "capture.wait_item",
        Some("`follow` `capture.live` until the track grows, then read what came with `capture.items`.")
    )
}
