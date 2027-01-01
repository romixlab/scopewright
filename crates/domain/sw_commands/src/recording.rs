//! `capture.record` in the caller's project: the devices and the cameras that one call records.

use crate::process::Process;
use crate::record_host::record_devices;
use crate::working::within;
use std::sync::Arc;
use sw_capture_api::{CaptureError, RecordErrorOwned, RecordSpecOwned, RecordStartedOwned};
use sw_session_host::calls::connection;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// Records what `spec` asks for in the caller's project: see [sw_recording::record::record].
pub(crate) async fn record(
    process: &Arc<Process>,
    cx: &CallContext,
    spec: RecordSpecOwned,
) -> Result<RecordStartedOwned, CallError<RecordErrorOwned>> {
    let of = process.fixed(cx)?;
    // noted before anything is waited for: a Stop meanwhile means these sources too
    let joined = sw_recording::record::running(&*of.1);
    let (spec, cameras) = crate::camera_record::split(spec);
    let cameras = crate::camera_record::Wanted::of(process, cx, cameras)?;
    let held = crate::decoders::can_open::HeldBefore::of(&of.1).await;
    let started = match (cameras, spec) {
        (None, Some(spec)) => within(&of, record_devices(process, cx, &of, (spec, joined))).await?,
        (Some(cameras), spec) => within(&of, cameras.record(cx, &of, (spec, joined))).await?,
        (None, None) => return Err(CallError::Api(CaptureError::NoSources.into())),
    };
    sw_script_track::recording(process, &of.1, connection(cx), true);
    held.attach_new(process, cx, &of.1).await;
    Ok(started)
}
