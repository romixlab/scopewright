//! `capture.record`: opens the sources asked for and writes their items on the current tape of the caller's session
//! until they or the recording stop. A stream another session records is refused, naming that session
//! ([sw_session_host::recorders]). A sound card's input is opened here too, and recorded onto a run of its own by a take
//! (DEV-19, [crate::sound_take]).
//!
//! Each source starts and stops on its own (TL-275): sources asked for while a run records join it, and
//! `capture.stop` of some sources lets the others go on. The run ends with its last source.

use crate::calls::{connection, invalid};
use crate::lines;
use crate::lock::locked;
use crate::marks;
use crate::process::Process;
use crate::session::tape_name;
use crate::sources::{Streaming, streaming};
use crate::state::Session;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_api_types::{LimitError, LookupError, SourceRefOwned, TapeRun, TimeRange};
use sw_capture::{DeviceClock, DeviceSource, Items, Now, OpenStream, Tick};
use sw_capture_api::{CaptureError, RECORD_SOURCES_MAX, RecordOntoOwned, RecordSpecOwned, StoppedTapeOwned};
use sw_devices::{DeviceStream, Feed, device_time};
use sw_session::{Joins, TapeError, Tapes};
use sw_session_api::ChangeKind;
use sw_session_host::recorders::ClaimId;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathAnswer, PathOp};
use wire_weaver::call::{CallError, Error};

/// What the background work that writes a recording is called.
const RECORDER: &str = "sw-recorder";

/// A source to record: a stream of a device, or a property of it to observe.
struct Picked<'a> {
    device: &'a Streaming,
    stream: &'a DeviceStream,
}

/// The streams a session claimed to record; they are let go unless they started.
struct Claimed<'a> {
    process: &'a Process,
    id: ClaimId,
    started: bool,
}

impl Drop for Claimed<'_> {
    fn drop(&mut self) {
        let mut recorders = locked(&self.process.recorders);
        if self.started {
            recorders.started(self.id);
        } else {
            recorders.release(self.id);
        }
    }
}

/// Claims the streams of `picked` for `session`: see [sw_session_host::recorders::Recorders::claim]. Leaves out of `picked`
/// those another session records.
fn claim<'a>(process: &'a Process, session: &Session, picked: &mut Vec<Picked<'_>>, every: bool) -> Result<Claimed<'a>, CaptureError> {
    let wanted: Vec<_> = picked.iter().map(Picked::source_ref).collect();
    let claimed = locked(&process.recorders).claim(session.id, session.recording(), &wanted, every);
    let (id, claimed) = claimed.map_err(|session| CaptureError::Taken { session })?;
    picked.retain(|source| claimed.contains(&source.source_ref()));
    Ok(Claimed { process, id, started: false })
}

/// Records what `spec` asks for in the caller's session; a source it names must open, one of "every live source" that
/// does not is logged and left out. While a run records, the sources join it; those it records already are left as
/// they are.
pub(crate) async fn record(process: &Arc<Process>, cx: &CallContext, spec: RecordSpecOwned) -> Result<TapeRun, CallError<CaptureError>> {
    let session = process.session(cx);
    let joins = joins(spec.onto)?;
    let devices = streaming(process, cx).await;
    let mut picked = match &spec.sources {
        Some(sources) => named(&devices, sources),
        None => every(&devices),
    }
    .map_err(CallError::Api)?;
    if let Some(at) = left_to_record(&session, &joins, &mut picked).map_err(CallError::Api)? {
        return Ok(at);
    }
    let mut claimed = claim(process, &session, &mut picked, spec.sources.is_none()).map_err(CallError::Api)?;
    let (sounds, picked): (Vec<_>, Vec<_>) = picked.into_iter().partition(|picked| picked.device.sound.is_some());
    let sounds = open_sounds(process, sounds, spec.sources.is_some())?;
    let clocks = clocks(&session, cx, &picked).await;
    let streams = open_all(process, cx, picked, &clocks, spec.sources.is_some()).await?;
    let tape = start_with_takes(&session, joins, streams, sounds)?;
    claimed.started = true;
    follow(process, cx, &session);
    Ok(tape)
}

/// Begins the parts of the lanes that follow a recording over the run `session` now records (TL-283), as the caller.
fn follow(process: &Process, cx: &CallContext, session: &Arc<Session>) {
    if let Ok(me) = process.actors.me(connection(cx)) {
        sw_jobs::fill(session, me.id);
    }
}

/// Leaves out of `picked` the sources `session` records already. Gives the run that records when none is left, as
/// there is nothing to add to it.
///
/// # Errors
///
/// [CaptureError::Recording] when a run records and `joins` asks for another tape; [CaptureError::Limit] when the
/// session would record more than [RECORD_SOURCES_MAX] sources.
fn left_to_record(session: &Session, joins: &Joins, picked: &mut Vec<Picked>) -> Result<Option<TapeRun>, CaptureError> {
    let recorded = recorded(session);
    picked.retain(|source| !recorded.contains(&source.source_ref()));
    if picked.len().saturating_add(recorded.len()) > RECORD_SOURCES_MAX {
        return Err(too_many(RECORD_SOURCES_MAX));
    }
    let Some((at, _)) = session.tapes().recording() else {
        return Ok(None);
    };
    if !matches!(joins, Joins::Gathering) {
        return Err(CaptureError::Recording);
    }
    Ok(picked.is_empty().then_some(at))
}

/// Starts the recording of `streams` in `session`, or adds them to the one running, and the takes of `sounds` beside
/// them; a take that does not begin takes them back. Refused when there is nothing to record.
fn start_with_takes(
    session: &Arc<Session>,
    joins: Joins,
    streams: Vec<OpenStream>,
    sounds: Sounds,
) -> Result<TapeRun, CallError<CaptureError>> {
    if streams.is_empty() && sounds.is_empty() {
        return Err(CallError::Api(CaptureError::NoSources));
    }
    let (tape, started) = start(session, joins, streams)?;
    if let Err(error) = begin_takes(session, tape, sounds) {
        session.change_tapes(|tapes| started.undo(tapes, session.clock.now()));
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
fn open_sounds(process: &Process, picked: Vec<Picked<'_>>, named: bool) -> Result<Sounds, CallError<CaptureError>> {
    let mut opened = Vec::with_capacity(picked.len());
    for picked in picked {
        let Some(input) = &picked.device.sound else { continue };
        match crate::sound_take::open(&picked.device.role, input, crate::take_layout::of(process, &picked.device.role)) {
            Ok(input) => opened.push(input),
            Err(error) if named => return Err(error.into()),
            Err(error) => marks::not_opened(&picked.device.role, &picked.stream.name, &error),
        }
    }
    Ok(opened)
}

#[cfg(target_arch = "wasm32")]
fn open_sounds(_process: &Process, _picked: Vec<Picked<'_>>, _named: bool) -> Result<Sounds, CallError<CaptureError>> {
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

/// What [start] began, to take it back.
enum Started {
    /// A new recording.
    Recording,
    /// These streams joined the recording that ran.
    Joined(Vec<SourceRefOwned>),
}

impl Started {
    /// Stops what it began at `now`.
    fn undo(&self, tapes: &mut Tapes, now: sw_api_types::SessionTime) {
        match self {
            Started::Recording => drop(tapes.stop_recording(now)),
            Started::Joined(joined) => drop(tapes.stop_streams(now, |source| joined.contains(&source_ref(source)))),
        }
    }
}

/// Starts writing `streams` on a run of `session` on the tape `joins` names, or on the run that records: only
/// [Joins::Gathering] joins it.
fn start(session: &Session, joins: Joins, streams: Vec<OpenStream>) -> Result<(TapeRun, Started), CallError<CaptureError>> {
    let clock = session.clock.clone();
    let now: Now = Arc::new(move || Tick(clock.now().raw()));
    let keys: Vec<SourceRefOwned> = streams.iter().map(|stream| source_ref(&stream.source)).collect();
    session.change_tapes(|tapes| {
        let at = session.clock.now();
        let (tape, work, started) = match (tapes.recording(), joins) {
            (Some(_), Joins::Gathering) => {
                let (tape, work) = tapes.join_recording(at, streams, now).map_err(tape_error)?;
                (tape, work, Started::Joined(keys))
            }
            (Some(_), _) => return Err(CallError::Api(CaptureError::Recording)),
            (None, joins) => {
                let (tape, work) = tapes.start_recording(at, joins, streams, now).map_err(tape_error)?;
                (tape, work, Started::Recording)
            }
        };
        for task in work {
            if let Err(error) = session.tasks.spawn(RECORDER, task) {
                // Nothing writes these streams: their tracks stay, and they record no more.
                started.undo(tapes, session.clock.now());
                return Err(Error::internal(format!("the recorder did not start: {error}")).into());
            }
        }
        Ok((tape, started))
    })
}

/// Stops recording `sources` in the caller's session at once, or every source with `None`; the run ends with its
/// last source. Refused while none of them records.
pub(crate) fn stop(
    process: &Process,
    cx: &CallContext,
    sources: Option<&[SourceRefOwned]>,
) -> Result<StoppedTapeOwned, CallError<CaptureError>> {
    let session = process.session(cx);
    let now = session.clock.now();
    let stopped = match sources {
        Some(sources) => stop_some(&session, sources, now),
        None => recorded(&session),
    };
    if stopped.is_empty() && sources.is_some() {
        return Err(CallError::Api(CaptureError::NotRecording));
    }
    locked(&process.recorders).let_go(session.id, &stopped);
    if sources.is_some() && !recorded(&session).is_empty() {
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
            name: tape_name(tape),
            range,
            ended: false,
        });
    }
    let ended = session.change_tapes(|tapes| {
        tapes.stop_recording(now).map(|(tape, run)| StoppedTapeOwned {
            tape: tape.id(),
            run: run.id(),
            name: tape_name(tape),
            range: TimeRange { start: run.start(), end: now },
            ended: true,
        })
    });
    // the sound cards' takes place their runs on the tape once stopped (DEV-19)
    #[cfg(not(target_arch = "wasm32"))]
    crate::sound_take::stop(&session);
    ended.ok_or(CallError::Api(CaptureError::NotRecording))
}

/// Stops the streams and takes of `sources` at `now`; gives those stopped.
fn stop_some(session: &Session, sources: &[SourceRefOwned], now: sw_api_types::SessionTime) -> Vec<SourceRefOwned> {
    let streams = session.change_tapes(|tapes| tapes.stop_streams(now, |source| sources.contains(&source_ref(source))));
    let mut stopped: Vec<SourceRefOwned> = streams.iter().map(source_ref).collect();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let takes = crate::sound_take::stop_some(session, sources);
        if !takes.is_empty() {
            session.note(ChangeKind::Capture);
        }
        stopped.extend(takes);
    }
    stopped
}

/// The sources `session` records now: its device streams and its sound cards' takes.
pub(crate) fn recorded(session: &Session) -> Vec<SourceRefOwned> {
    let mut recorded: Vec<SourceRefOwned> = session.tapes().recorded().into_iter().map(source_ref).collect();
    #[cfg(not(target_arch = "wasm32"))]
    recorded.extend(crate::sound_take::recorded(session));
    recorded
}

/// A recorded stream as `session.sources.list` names it.
fn source_ref(source: &DeviceSource) -> SourceRefOwned {
    crate::sources::source_ref(&source.role, &source.stream)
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
        if let Feed::Property { batched } = self.stream.feed {
            return crate::observing::open(&*self.device.device, cx, &self.stream.path, batched).await;
        }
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

/// Every stream that can be recorded: a device has far more properties than a recording asks for, so those are named.
fn every(devices: &[Streaming]) -> Result<Vec<Picked<'_>>, CaptureError> {
    let streams = devices.iter().flat_map(|device| device.streams.iter().map(move |stream| Picked { device, stream }));
    let picked: Vec<_> = streams
        .filter(|source| source.stream.blocked.is_none() && source.stream.feed == Feed::Stream)
        .collect();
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
