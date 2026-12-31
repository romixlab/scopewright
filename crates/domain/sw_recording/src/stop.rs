//! Stops what a session records, a source of it or the whole run, and tells what it records.
//!
//! [crate::record] starts the recordings.

use crate::host::{RecordHost, RecordedSession};
use sw_api_types::{SessionTime, SourceRefOwned, TimeRange};
use sw_capture::DeviceSource;
use sw_capture::delay::track_name;
use sw_capture_api::{CaptureError, StoppedTapeOwned};
use sw_jobs::Host as _;
use sw_session::Stopped;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// Stops recording `sources` in the caller's session at once, or every source with `None`; the run ends with its
/// last source. Refused while none of them records.
pub fn stop<H: RecordHost>(
    process: &H,
    cx: &CallContext,
    sources: Option<&[SourceRefOwned]>,
) -> Result<StoppedTapeOwned, CallError<CaptureError>> {
    stop_in(process, &*process.session_of(cx)?, sources, Stopped::Asked)
}

/// Stops `source` in `session` because of `why`, as its wait for its device ended (REC-19), and the run with its last source.
pub(crate) fn stop_source<H: RecordHost>(process: &H, session: &H::Session, source: SourceRefOwned, why: Stopped) {
    // refused when a stop came first: it is stopped then
    stop_in(process, session, Some(&[source]), why).ok();
}

/// [stop] in `session`.
fn stop_in<H: RecordHost>(
    process: &H,
    session: &H::Session,
    sources: Option<&[SourceRefOwned]>,
    why: Stopped,
) -> Result<StoppedTapeOwned, CallError<CaptureError>> {
    let now = session.clock().now();
    let stopped = match sources {
        Some(sources) => stop_some(session, sources, (now, why)),
        None => recorded(session),
    };
    if stopped.is_empty() && sources.is_some() {
        return Err(CallError::Api(CaptureError::NotRecording));
    }
    locked(process.recorders()).let_go(session.id(), &stopped);
    if sources.is_some() && !recorded(session).is_empty() {
        let tapes = session.tapes();
        let (at, _) = tapes.recording().ok_or(CallError::Api(CaptureError::NotRecording))?;
        let tape = tapes
            .list()
            .iter()
            .find(|tape| tape.id() == at.tape)
            .ok_or(CallError::Api(CaptureError::NotRecording))?;
        let start = tape.runs().iter().find(|run| run.id() == at.run).map_or(now, sw_session::Run::start);
        let range = TimeRange { start, end: now };
        return Ok(StoppedTapeOwned {
            tape: at.tape,
            run: at.run,
            name: tape.name().clone(),
            range,
            ended: false,
        });
    }
    let ended = session.change_tapes(|tapes| {
        tapes.stop_recording(now).map(|(tape, run)| StoppedTapeOwned {
            tape: tape.id(),
            run: run.id(),
            name: tape.name().clone(),
            range: TimeRange { start: run.start(), end: now },
            ended: true,
        })
    });
    // the sound cards' takes place their runs on the tape once stopped (DEV-19)
    #[cfg(not(target_arch = "wasm32"))]
    crate::takes::stop(session);
    ended.ok_or(CallError::Api(CaptureError::NotRecording))
}

/// Whether a stop of `sources` ends `recorded`: one of them, or the delay of one, which is measured only while that one
/// records (REC-26).
fn is_ended(recorded: &SourceRefOwned, sources: &[SourceRefOwned]) -> bool {
    let measures = |of: &SourceRefOwned| of.role == recorded.role && track_name(of.path.as_str()) == recorded.path.as_str();
    sources.contains(recorded) || sources.iter().any(measures)
}

/// Stops the streams and takes of `sources` at `at` because of a reason; gives those stopped.
fn stop_some<S: RecordedSession>(session: &S, sources: &[SourceRefOwned], at: (SessionTime, Stopped)) -> Vec<SourceRefOwned> {
    let streams = session.change_tapes(|tapes| tapes.stop_streams(at, |source| is_ended(&source_ref(source), sources)));
    let stopped = streams.iter().map(source_ref);
    #[cfg(not(target_arch = "wasm32"))]
    let stopped = {
        let takes = crate::takes::stop_some(session, sources);
        if !takes.is_empty() {
            session.note(ChangeKind::Capture);
        }
        stopped.chain(takes)
    };
    stopped.collect()
}

/// The sources `session` records now: its device streams and its sound cards' takes.
pub fn recorded<S: RecordedSession>(session: &S) -> Vec<SourceRefOwned> {
    let recorded: Vec<SourceRefOwned> = session.tapes().recorded().into_iter().map(source_ref).collect();
    #[cfg(not(target_arch = "wasm32"))]
    let recorded = [recorded, crate::takes::recorded(session)].concat();
    recorded
}

/// A recorded stream as `session.sources.list` names it.
pub(crate) fn source_ref(source: &DeviceSource) -> SourceRefOwned {
    sw_session_host::recorders::source_ref(&source.role, &source.stream)
}
