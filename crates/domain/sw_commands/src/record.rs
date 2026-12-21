//! `capture.record`: opens the sources asked for and writes their items on the current tape of the caller's session
//! until the recording stops. A stream another session records is refused, naming that session ([sw_session_host::recorders]).
//! A sound card's input is opened here too, and recorded onto a run of its own by a take (DEV-19, [crate::sound_take]).

use crate::calls::invalid;
use crate::lines;
use crate::lock::locked;
use crate::marks;
use crate::process::Process;
use crate::sources::{Streaming, streaming};
use crate::state::Session;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_api_types::{LimitError, LookupError, SessionId, SourceRefOwned, TapeRun};
use sw_capture::{DeviceClock, DeviceSource, Items, Now, OpenStream, Tick};
use sw_capture_api::{CaptureError, RECORD_SOURCES_MAX, RecordOntoOwned, RecordSpecOwned};
use sw_devices::{DeviceStream, device_time};
use sw_session::{Joins, TapeError};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathAnswer, PathOp};
use wire_weaver::call::{CallError, Error};

/// What the background work that writes a recording is called.
const RECORDER: &str = "sw-recorder";

/// A source to record: a stream of a device.
struct Picked<'a> {
    device: &'a Streaming,
    stream: &'a DeviceStream,
}

/// The streams a session claimed for its recording; they are let go unless the recording started.
struct Claimed<'a> {
    process: &'a Process,
    session: SessionId,
    started: bool,
}

impl Drop for Claimed<'_> {
    fn drop(&mut self) {
        let mut recorders = locked(&self.process.recorders);
        if self.started {
            recorders.started(self.session);
        } else {
            recorders.release(self.session);
        }
    }
}

/// Claims the streams of `picked` for `session`: see [sw_session_host::recorders::Recorders::claim]. Leaves out of `picked`
/// those another session records.
fn claim<'a>(process: &'a Process, session: &Session, picked: &mut Vec<Picked<'_>>, every: bool) -> Result<Claimed<'a>, CaptureError> {
    let wanted: Vec<_> = picked.iter().map(Picked::source_ref).collect();
    let claimed = locked(&process.recorders).claim(session.id, session.recording(), &wanted, every);
    let claimed = claimed.map_err(|session| CaptureError::Taken { session })?;
    picked.retain(|source| claimed.contains(&source.source_ref()));
    Ok(Claimed { process, session: session.id, started: false })
}

/// Records what `spec` asks for in the caller's session; a source it names must open, one of "every live source" that
/// does not is logged and left out.
pub(crate) async fn record(process: &Arc<Process>, cx: &CallContext, spec: RecordSpecOwned) -> Result<TapeRun, CallError<CaptureError>> {
    let session = process.session(cx);
    if session.tapes().recording().is_some() {
        return Err(CallError::Api(CaptureError::Recording));
    }
    let joins = joins(spec.onto)?;
    let devices = streaming(process, cx).await;
    let mut picked = match &spec.sources {
        Some(sources) => named(&devices, sources).map_err(CallError::Api)?,
        None => every(&devices).map_err(CallError::Api)?,
    };
    let mut claimed = claim(process, &session, &mut picked, spec.sources.is_none()).map_err(CallError::Api)?;
    let (sounds, picked): (Vec<_>, Vec<_>) = picked.into_iter().partition(|picked| picked.device.sound.is_some());
    let sounds = open_sounds(sounds, spec.sources.is_some())?;
    let clocks = clocks(&session, cx, &picked).await;
    let streams = open_all(process, cx, picked, &clocks, spec.sources.is_some()).await?;
    let tape = start_with_takes(&session, joins, streams, sounds)?;
    claimed.started = true;
    Ok(tape)
}

/// Starts the recording of `streams` in `session` and the takes of `sounds` beside it; a take that does not begin
/// stops the recording again. Refused when there is nothing to record.
fn start_with_takes(
    session: &Arc<Session>,
    joins: Joins,
    streams: Vec<OpenStream>,
    sounds: Sounds,
) -> Result<TapeRun, CallError<CaptureError>> {
    if streams.is_empty() && sounds.is_empty() {
        return Err(CallError::Api(CaptureError::NoSources));
    }
    let tape = start(session, joins, streams)?;
    if let Err(error) = begin_takes(session, tape, sounds) {
        session.change_tapes(|tapes| tapes.stop_recording(session.clock.now()).is_some());
        return Err(error.into());
    }
    Ok(tape)
}

/// Sound cards' inputs opened for a recording.
#[cfg(not(target_arch = "wasm32"))]
type Sounds = Vec<crate::sound_take::Opened>;

/// The browser opens no sound card.
#[cfg(target_arch = "wasm32")]
type Sounds = Vec<core::convert::Infallible>;

/// Opens the sound cards' inputs of `picked`. One that does not open ends the call when the sources were `named`;
/// else it is logged and left out.
#[cfg(not(target_arch = "wasm32"))]
fn open_sounds(picked: Vec<Picked<'_>>, named: bool) -> Result<Sounds, CallError<CaptureError>> {
    let mut opened = Vec::with_capacity(picked.len());
    for picked in picked {
        let Some(input) = &picked.device.sound else { continue };
        match crate::sound_take::open(&picked.device.role, input) {
            Ok(input) => opened.push(input),
            Err(error) if named => return Err(error.into()),
            Err(error) => marks::not_opened(&picked.device.role, &picked.stream.name, &error),
        }
    }
    Ok(opened)
}

#[cfg(target_arch = "wasm32")]
fn open_sounds(_picked: Vec<Picked<'_>>, _named: bool) -> Result<Sounds, CallError<CaptureError>> {
    Ok(Vec::new())
}

/// Begins the takes of `sounds` in `session`, their runs to join the recording's tape.
#[cfg(not(target_arch = "wasm32"))]
fn begin_takes(session: &Arc<Session>, tape: TapeRun, sounds: Sounds) -> Result<(), Error> {
    if sounds.is_empty() {
        return Ok(());
    }
    crate::sound_take::begin(session, tape.tape, sounds)
}

#[cfg(target_arch = "wasm32")]
fn begin_takes(_session: &Arc<Session>, _tape: TapeRun, _sounds: Sounds) -> Result<(), Error> {
    Ok(())
}

/// The tape a recording asked to go `onto` joins.
fn joins(onto: RecordOntoOwned) -> Result<Joins, CallError<CaptureError>> {
    match onto {
        RecordOntoOwned::Gathering => Ok(Joins::Gathering),
        RecordOntoOwned::Own { name } if name.as_ref().is_some_and(|name| name.trim().is_empty()) => {
            Err(invalid(0, "a tape name is not blank"))
        }
        RecordOntoOwned::Own { name } => Ok(Joins::Own(name)),
        RecordOntoOwned::Unknown(_) => Err(invalid(0, "a tape to record onto of a later version")),
    }
}

/// Opens the streams of `picked`. One that does not open ends the call when the sources were `named`; else it is
/// logged and left out.
async fn open_all(
    process: &Process,
    cx: &CallContext,
    picked: Vec<Picked<'_>>,
    clocks: &BTreeMap<String, DeviceClock>,
    named: bool,
) -> Result<Vec<OpenStream>, CallError<CaptureError>> {
    let mut streams = Vec::with_capacity(picked.len());
    for picked in picked {
        match picked.open(cx).await {
            Ok(items) => streams.push(OpenStream {
                source: picked.source(process),
                items,
                clock: clocks.get(&picked.device.role).copied(),
            }),
            Err(error) if named => return Err(error.into()),
            Err(error) => marks::not_opened(&picked.device.role, &picked.stream.name, &error),
        }
    }
    Ok(streams)
}

/// The clocks of the devices of `picked` that tell their time, by role: they place stamped items and the head times
/// of counted streams. One that does not answer is logged and left out: its items are placed at their arrival.
async fn clocks(session: &Session, cx: &CallContext, picked: &[Picked<'_>]) -> BTreeMap<String, DeviceClock> {
    let now = || Tick(session.clock.now().raw());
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

/// Starts writing `streams` on a run of `session` on the tape `joins` names.
fn start(session: &Session, joins: Joins, streams: Vec<OpenStream>) -> Result<TapeRun, CallError<CaptureError>> {
    let clock = session.clock.clone();
    let now: Now = Arc::new(move || Tick(clock.now().raw()));
    session.change_tapes(|tapes| {
        let (tape, work) = tapes.start_recording(session.clock.now(), joins, streams, now).map_err(tape_error)?;
        if let Err(error) = session.tasks.spawn(RECORDER, work) {
            // Nothing writes the tape: it stays, empty, and the session records no more.
            tapes.stop_recording(session.clock.now());
            return Err(Error::internal(format!("the recorder did not start: {error}")).into());
        }
        Ok(tape)
    })
}

impl Picked<'_> {
    /// The stream as `session.sources.list` names it.
    fn source_ref(&self) -> SourceRefOwned {
        crate::sources::source_ref(&self.device.role, self.stream)
    }

    /// The stream as a source of a recording: the extent of its items from the lines the session set, the device it
    /// comes from as the bench last found it (TL-274).
    fn source(&self, process: &Process) -> DeviceSource {
        DeviceSource {
            role: self.device.role.clone(),
            api: self.device.api.clone(),
            hash: self.device.hash.clone(),
            stream: self.stream.clone(),
            extent: lines::extent(&process.lines, &self.device.role, &self.device.api, &self.stream.path),
            origin: crate::hub::origin(process, &self.device.role),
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
        TapeError::TooMany { max } | TapeError::Full { max } => CallError::Api(too_many(max)),
        error => {
            marks::not_recorded(&error);
            Error::internal(error.to_string()).into()
        }
    }
}
