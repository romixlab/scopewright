//! `capture.record`: opens the sources asked for and writes their items on the current tape until the recording stops.

use crate::calls::invalid;
use crate::lines::{self, Lines};
use crate::marks;
use crate::shared::Shared;
use crate::sources::{Streaming, streaming};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_api_types::{LimitError, LookupError, SourceRefOwned, TAPE_NAME_MAX, TapeId};
use sw_capture::{DeviceClock, DeviceSource, Items, Now, OpenStream, Tick};
use sw_capture_api::{CaptureError, RECORD_SOURCES_MAX, RecordSpecOwned};
use sw_devices::{DeviceStream, device_time};
use sw_session::TapeError;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathAnswer, PathOp};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What the background work that writes a recording is called.
const RECORDER: &str = "sw-recorder";

/// A source to record: a stream of a device.
struct Picked<'a> {
    device: &'a Streaming,
    stream: &'a DeviceStream,
}

/// Records what `spec` asks for; a source it names must open, one of "every live source" that does not is logged and
/// left out.
pub(crate) async fn record(shared: &Arc<Shared>, cx: &CallContext, spec: RecordSpecOwned) -> Result<TapeId, CallError<CaptureError>> {
    if shared.tapes().recording().is_some() {
        return Err(CallError::Api(CaptureError::Recording));
    }
    if spec.name.as_ref().is_some_and(|name| name.trim().is_empty()) {
        return Err(invalid(0, "a tape name is not blank"));
    }
    let devices = streaming(shared, cx).await;
    let picked = match &spec.sources {
        Some(sources) => named(&devices, sources).map_err(CallError::Api)?,
        None => every(&devices).map_err(CallError::Api)?,
    };
    let clocks = clocks(shared, cx, &picked).await;
    let mut streams = Vec::with_capacity(picked.len());
    for picked in picked {
        match picked.open(cx).await {
            Ok(items) => streams.push(OpenStream {
                source: picked.source(&shared.lines),
                items,
                clock: clocks.get(&picked.device.role).copied(),
            }),
            Err(error) if spec.sources.is_some() => return Err(error.into()),
            Err(error) => marks::not_opened(&picked.device.role, &picked.stream.name, &error),
        }
    }
    if streams.is_empty() {
        return Err(CallError::Api(CaptureError::NoSources));
    }
    start(shared, spec.name, streams)
}

/// The clocks of the devices of `picked` that tell their time, by role: they place stamped items and the head times
/// of counted streams. One that does not answer is logged and left out: its items are placed at their arrival.
async fn clocks(shared: &Shared, cx: &CallContext, picked: &[Picked<'_>]) -> BTreeMap<String, DeviceClock> {
    let now = || Tick(shared.clock.now().raw());
    let mut clocks = BTreeMap::new();
    let mut asked = BTreeSet::new();
    for source in picked {
        let device = source.device;
        let Some(path) = &device.clock else { continue };
        if !asked.insert(&device.role) {
            continue;
        }
        let sent = now();
        match device_time(&*device.device, cx, path).await {
            Ok(time) => clocks.extend(DeviceClock::read(time, sent, now()).map(|clock| (device.role.clone(), clock))),
            Err(error) => marks::no_clock(&device.role, &error),
        }
    }
    clocks
}

/// Starts writing `streams` on the current tape.
fn start(
    shared: &Arc<Shared>,
    name: Option<MaxLen<String, TAPE_NAME_MAX>>,
    streams: Vec<OpenStream>,
) -> Result<TapeId, CallError<CaptureError>> {
    let clock = shared.clock.clone();
    let now: Now = Arc::new(move || Tick(clock.now().raw()));
    shared.change_tapes(|tapes| {
        let (tape, work) = tapes.start_recording(shared.clock.now(), name, streams, now).map_err(tape_error)?;
        if let Err(error) = shared.tasks.spawn(RECORDER, work) {
            // Nothing writes the tape: it stays, empty, and the session records no more.
            tapes.stop_recording(shared.clock.now());
            return Err(Error::internal(format!("the recorder did not start: {error}")).into());
        }
        Ok(tape)
    })
}

impl Picked<'_> {
    /// The stream as a source of a recording, the extent of its items from the lines the session set.
    fn source(&self, lines: &Arc<Lines>) -> DeviceSource {
        DeviceSource {
            role: self.device.role.clone(),
            api: self.device.api.clone(),
            hash: self.device.hash.clone(),
            stream: self.stream.clone(),
            extent: lines::extent(lines, &self.device.role, &self.device.api, &self.stream.path),
        }
    }

    async fn open(&self, cx: &CallContext) -> Result<Items, Error> {
        match self.device.device.request(cx, &self.stream.path, PathOp::Open(Vec::new())).await? {
            PathAnswer::Positioned { items, .. } => Ok(Items::Positioned(items)),
            opened => opened.into_stream().map(Items::Plain),
        }
    }
}

/// The sources named, each once.
fn named<'a>(devices: &'a [Streaming], sources: &[SourceRefOwned]) -> Result<Vec<Picked<'a>>, CaptureError> {
    let mut picked = Vec::with_capacity(sources.len());
    for (at, source) in sources.iter().enumerate() {
        if sources.iter().take(at).any(|earlier| earlier == source) {
            continue;
        }
        let device = devices.iter().find(|device| device.role == source.role.0.as_str());
        let device = device.ok_or(CaptureError::Lookup { lookup: LookupError::UnknownRole })?;
        let stream = device.streams.iter().find(|stream| stream.name == source.path.as_str());
        let stream = stream.ok_or(CaptureError::Lookup { lookup: LookupError::UnknownSource })?;
        if stream.blocked.is_some() {
            return Err(CaptureError::NotRecordable);
        }
        picked.push(Picked { device, stream });
    }
    Ok(picked)
}

/// Every source that can be recorded.
fn every(devices: &[Streaming]) -> Result<Vec<Picked<'_>>, CaptureError> {
    let streams = devices.iter().flat_map(|device| device.streams.iter().map(move |stream| Picked { device, stream }));
    let picked: Vec<_> = streams.filter(|source| source.stream.blocked.is_none()).collect();
    if picked.len() > RECORD_SOURCES_MAX {
        return Err(too_many(RECORD_SOURCES_MAX));
    }
    Ok(picked)
}

/// More than `max` at once.
pub(crate) fn too_many(max: usize) -> CaptureError {
    let max = u32::try_from(max).expect("a limit fits u32");
    CaptureError::Limit { limit: LimitError::TooMany { max } }
}

fn tape_error(error: TapeError) -> CallError<CaptureError> {
    match error {
        TapeError::Recording => CallError::Api(CaptureError::Recording),
        TapeError::TooMany { max } => CallError::Api(too_many(max)),
        error => {
            marks::not_recorded(&error);
            Error::internal(error.to_string()).into()
        }
    }
}
