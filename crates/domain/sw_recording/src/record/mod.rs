//! `capture.record`: opens the sources asked for and writes their items on the current tape of the caller's session
//! until they or the recording stop. A stream another session records is refused, naming that session
//! ([sw_session_host::recorders]). A sound card's input is opened here too, and recorded onto a run of its own by a take
//! (DEV-19, [crate::sound_take]).
//!
//! Each source starts and stops on its own (TL-275): sources asked for while a run records join it, and
//! `capture.stop` of some sources lets the others go on. The run ends with its last source. A source that does not open
//! is left out, and the answer says why (`refused`).
//!
//! A stream whose device leaves is opened again once it is back (TL-4, `reopen`), and the drift of each device's clock
//! is followed meanwhile (DEV-6, [FollowedClock]). A sound card's take goes on the same way (REC-19).

mod refused;
mod reopen;
mod sounds;

use crate::host::{RecordHost, RecordedSession};
use crate::lines;
use crate::marks;
use crate::sources::{Streaming, connect_closed, device_key, streaming};
use refused::Refused;
use reopen::Opener;
use sounds::{Sounds, begin_takes, open_sounds};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_actors::ProjectKey;
use sw_api_types::{LookupError, SourceRefOwned, TapeRun, TimeRange};
use sw_capture::{DeviceSource, Now, OpenStream, Tick};
use sw_capture_api::{
    CaptureError, RECORD_SOURCES_MAX, RecordErrorOwned, RecordOntoOwned, RecordSpecOwned, RecordStartedOwned, RefusedSourceOwned,
    StoppedTapeOwned,
};
use sw_devices::{DeviceStream, Feed};
use sw_jobs::Host as _;
use sw_session::{Joins, Stopped, TapeError, Tapes};
use sw_session_api::{ChangeKind, WhenBack};
use sw_session_host::calls::{connection, invalid};
use sw_session_host::device_clock::{self, FollowedClock};
use sw_session_host::lock::locked;
use sw_session_host::recorders::ClaimId;
use sw_track_reads::too_many;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What the background work that writes a recording is called.
const RECORDER: &str = "sw-recorder";

/// A source to record: a stream of a device, or a property of it to observe.
struct Picked<'a> {
    device: &'a Streaming,
    stream: &'a DeviceStream,
}

/// The streams a session claimed to record; they are let go unless they started.
struct Claimed<'a, H: RecordHost> {
    process: &'a H,
    id: ClaimId,
    started: bool,
}

impl<H: RecordHost> Drop for Claimed<'_, H> {
    fn drop(&mut self) {
        let mut recorders = locked(self.process.recorders());
        if self.started {
            recorders.started(self.id);
        } else {
            recorders.release(self.id);
        }
    }
}

/// Claims the streams of `picked` for `session`: see [sw_session_host::recorders::Recorders::claim]. Leaves out of `picked`
/// those another session records.
fn claim<'a, H: RecordHost>(
    process: &'a H,
    session: &H::Session,
    picked: &mut Vec<Picked<'_>>,
    every: bool,
) -> Result<Claimed<'a, H>, CaptureError> {
    let wanted: Vec<_> = picked.iter().map(Picked::source_ref).collect();
    let claimed = locked(process.recorders()).claim(session.id(), session.recording(), &wanted, every);
    let (id, claimed) = claimed.map_err(|session| CaptureError::Taken { session })?;
    picked.retain(|source| claimed.contains(&source.source_ref()));
    Ok(Claimed { process, id, started: false })
}

/// Records what `spec` asks for in `of`, the caller's project and its session. A source that does not open is logged
/// and left out, and named in the answer, as are those `closed` holds: sound cards that did not connect. It is an error
/// when none opens. While a run records, the sources join it; those it records already are left as they are.
pub async fn record<H: RecordHost>(
    process: &Arc<H>,
    cx: &CallContext,
    of: &(ProjectKey, Arc<H::Session>),
    (mut spec, closed): (RecordSpecOwned, Vec<RefusedSourceOwned>),
) -> Result<RecordStartedOwned, CallError<RecordErrorOwned>> {
    let mut refused = Refused::from(closed);
    if let Some(sources) = &mut spec.sources {
        let left = sources.iter().filter(|source| !refused.has(source)).cloned().collect();
        *sources = MaxLen::new(left).expect("no more than were asked for");
    }
    let begun = opened_only(process, cx, of, spec, &mut refused).await;
    match begun.map_err(|error| error.map_api(RecordErrorOwned::from))? {
        Some(TapeRun { tape, run }) => Ok(RecordStartedOwned { tape, run, refused: refused.listed() }),
        None => Err(CallError::Api(RecordErrorOwned::NoneOpened { refused: refused.listed() })),
    }
}

/// Connects the sound cards `spec` names that are found but closed; those that do not connect, with why.
pub async fn connect<H: RecordHost>(process: &Arc<H>, cx: &CallContext, spec: &RecordSpecOwned) -> Vec<RefusedSourceOwned> {
    let mut closed = Vec::new();
    for source in spec.sources.iter().flat_map(|sources| sources.as_slice()) {
        let is_told = closed.iter().any(|refused: &RefusedSourceOwned| refused.source == *source);
        if !is_told && let Err(error) = connect_closed(process, cx, &source.role).await {
            closed.push(refused::not_connected(source.clone(), &error));
        }
    }
    closed
}

/// [record]s those that open and adds the others to `refused`; the run, or `None` when none opened and none of those
/// asked for records already.
async fn opened_only<H: RecordHost>(
    process: &Arc<H>,
    cx: &CallContext,
    of: &(ProjectKey, Arc<H::Session>),
    spec: RecordSpecOwned,
    refused: &mut Refused,
) -> Result<Option<TapeRun>, CallError<CaptureError>> {
    let session = &of.1;
    let joins = joins(spec.onto)?;
    let devices = streaming(&**process, cx).await;
    let mut picked = asked_for(&devices, spec.sources.as_ref().map(|sources| sources.as_slice())).map_err(CallError::Api)?;
    if picked.is_empty() && !refused.is_empty() {
        return Ok(None);
    }
    let asked = picked.len();
    if let Some(at) = left_to_record(&**session, &joins, &mut picked).map_err(CallError::Api)? {
        return Ok(Some(at));
    }
    let records_some = picked.len() < asked;
    let mut claimed = claim(&**process, &**session, &mut picked, spec.sources.is_none()).map_err(CallError::Api)?;
    let wanted: Vec<_> = picked.iter().map(Picked::source_ref).collect();
    let (sounds, picked): (Vec<_>, Vec<_>) = picked.into_iter().partition(|picked| picked.device.sound.is_some());
    let sounds = open_sounds(process, sounds, refused);
    let mut clocks = clocks(&**session, cx, &picked).await;
    let streams = open_all((process, session, claimed.id), cx, picked, &clocks, refused).await;
    let Some(tape) = start_with_takes(of, joins, streams, sounds, refused)? else {
        let running = session.tapes().recording().map(|(at, _)| at);
        return Ok(running.filter(|_| records_some));
    };
    locked(process.recorders()).let_go(session.id(), &refused.sources());
    claimed.started = true;
    let begun = wanted.iter().filter(|source| !refused.has(source));
    let roles: BTreeSet<String> = begun.map(|source| source.role.0.as_str().to_owned()).collect();
    clocks.retain(|role, _| roles.contains(role));
    go_on_when_back(&**process, &roles);
    follow(&**process, cx, session, &clocks);
    Ok(Some(tape))
}

/// Has the recordings of the devices under `roles` go on by themselves again when those come back: a Stop waiting ended
/// the wait of an earlier recording only (REC-19).
fn go_on_when_back<H: RecordHost>(process: &H, roles: &BTreeSet<String>) {
    let mut changed = false;
    for role in roles {
        let key = device_key(process, role);
        if process.inputs().when_back(&key) != WhenBack::Resume {
            // a device with a choice has its room
            changed |= process.inputs().set_when_back(&key, WhenBack::Resume);
        }
    }
    if changed {
        process.note(ChangeKind::Sources);
    }
}

/// Begins what goes on beside the recording of `session`: `clocks` are read again and again (DEV-6), and the lanes that
/// follow a recording get their parts over its run (TL-283), as the caller.
fn follow<H: RecordHost>(process: &H, cx: &CallContext, session: &Arc<H::Session>, clocks: &BTreeMap<String, Arc<FollowedClock>>) {
    for clock in clocks.values() {
        device_clock::follow(clock, *cx, &**session.tasks());
    }
    if let Ok(me) = process.actors().me(connection(cx)) {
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
fn left_to_record<S: RecordedSession>(session: &S, joins: &Joins, picked: &mut Vec<Picked>) -> Result<Option<TapeRun>, CaptureError> {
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
/// them; a take that does not begin goes to `refused`. `None` when nothing is left to record, and nothing runs then.
fn start_with_takes<H: RecordHost>(
    of: &(ProjectKey, Arc<H::Session>),
    joins: Joins,
    streams: Vec<OpenStream>,
    sounds: Sounds<H>,
    refused: &mut Refused,
) -> Result<Option<TapeRun>, CallError<CaptureError>> {
    let (opened, takes) = (streams.len(), sounds.len());
    if opened == 0 && takes == 0 {
        return if refused.is_empty() {
            Err(CallError::Api(CaptureError::NoSources))
        } else {
            Ok(None)
        };
    }
    let session = &of.1;
    let (tape, started) = start(of, joins, streams)?;
    let failed = begin_takes(session, tape, sounds, refused);
    if opened == 0 && failed == takes {
        session.change_tapes(|tapes| started.undo(tapes, session.clock().now()));
        return Ok(None);
    }
    Ok(Some(tape))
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

/// Opens the streams of `picked`. One that does not open is logged and goes to `refused`.
async fn open_all<H: RecordHost>(
    (process, session, claim): (&Arc<H>, &Arc<H::Session>, ClaimId),
    cx: &CallContext,
    picked: Vec<Picked<'_>>,
    clocks: &BTreeMap<String, Arc<FollowedClock>>,
    refused: &mut Refused,
) -> Vec<OpenStream> {
    let mut streams = Vec::with_capacity(picked.len());
    for picked in picked {
        let clock = clocks.get(&picked.device.role);
        // taken first: what it answers holds for this connection
        let connection = picked.device.connection();
        let opener = Opener::new((process, session, claim), cx, picked.device, picked.stream, clock.cloned());
        let items = opener.items().await;
        crate::sources::opened(&**process, &picked.source_ref(), connection.as_ref(), items.as_ref().err());
        match items {
            Ok(items) => streams.push(OpenStream {
                source: picked.source(&**process),
                items,
                clock: clock.and_then(|clock| clock.now()),
            }),
            Err(error) => {
                marks::not_opened(&picked.device.role, &picked.stream.name, &error);
                refused.add(picked.source_ref(), refused::refusal(&error));
            }
        }
    }
    streams
}

/// The clocks of the devices of `picked` that tell their time, by role: they place stamped items and the head times
/// of counted streams. One that does not answer is logged: its items are placed at their arrival until it does.
async fn clocks<S: RecordedSession>(session: &S, cx: &CallContext, picked: &[Picked<'_>]) -> BTreeMap<String, Arc<FollowedClock>> {
    let mut clocks = BTreeMap::new();
    for Picked { device, .. } in picked {
        let Some(path) = &device.clock else { continue };
        if clocks.contains_key(&device.role) {
            continue;
        }
        let clock = FollowedClock::new(&device.role, &device.device, path, session.clock());
        clock.read_anew(cx).await;
        clocks.insert(device.role.clone(), Arc::new(clock));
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
            Started::Recording => drop(tapes.stop_recording_for(now, Stopped::NotStarted)),
            Started::Joined(joined) => drop(tapes.stop_streams((now, Stopped::NotStarted), |source| joined.contains(&source_ref(source)))),
        }
    }
}

/// Starts writing `streams` on a run of `session` on the tape `joins` names, or on the run that records: only
/// [Joins::Gathering] joins it. Refused once the project closed: its session holds another one then.
fn start<S: RecordedSession>(
    (key, session): &(ProjectKey, Arc<S>),
    joins: Joins,
    streams: Vec<OpenStream>,
) -> Result<(TapeRun, Started), CallError<CaptureError>> {
    let clock = session.clock().clone();
    let now: Now = Arc::new(move || Tick(clock.now().raw()));
    let keys: Vec<SourceRefOwned> = streams.iter().map(|stream| source_ref(&stream.source)).collect();
    session.change_tapes(|tapes| {
        // a project ends before its tapes go, so it stays open while these are held
        session.still_holds(*key)?;
        let at = session.clock().now();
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
            if let Err(error) = session.tasks().spawn(RECORDER, task) {
                // Nothing writes these streams: their tracks stay, and they record no more.
                started.undo(tapes, session.clock().now());
                return Err(Error::internal(format!("the recorder did not start: {error}")).into());
            }
        }
        Ok((tape, started))
    })
}

/// Stops recording `sources` in the caller's session at once, or every source with `None`; the run ends with its
/// last source. Refused while none of them records.
pub fn stop<H: RecordHost>(
    process: &H,
    cx: &CallContext,
    sources: Option<&[SourceRefOwned]>,
) -> Result<StoppedTapeOwned, CallError<CaptureError>> {
    stop_in(process, &*process.session_of(cx)?, sources)
}

/// Stops `source` in `session` as its wait for its device ended (REC-19), and the run with its last source.
pub(crate) fn stop_source<H: RecordHost>(process: &H, session: &H::Session, source: SourceRefOwned) {
    // refused when a stop came first: it is stopped then
    stop_in(process, session, Some(&[source])).ok();
}

/// [stop] in `session`.
fn stop_in<H: RecordHost>(
    process: &H,
    session: &H::Session,
    sources: Option<&[SourceRefOwned]>,
) -> Result<StoppedTapeOwned, CallError<CaptureError>> {
    let now = session.clock().now();
    let stopped = match sources {
        Some(sources) => stop_some(session, sources, now),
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
    crate::sound_take::stop(session);
    ended.ok_or(CallError::Api(CaptureError::NotRecording))
}

/// Stops the streams and takes of `sources` at `now`; gives those stopped.
fn stop_some<S: RecordedSession>(session: &S, sources: &[SourceRefOwned], now: sw_api_types::SessionTime) -> Vec<SourceRefOwned> {
    let streams = session.change_tapes(|tapes| tapes.stop_streams((now, Stopped::Asked), |source| sources.contains(&source_ref(source))));
    let stopped = streams.iter().map(source_ref);
    #[cfg(not(target_arch = "wasm32"))]
    let stopped = {
        let takes = crate::sound_take::stop_some(session, sources);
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
    let recorded = [recorded, crate::sound_take::recorded(session)].concat();
    recorded
}

/// A recorded stream as `session.sources.list` names it.
fn source_ref(source: &DeviceSource) -> SourceRefOwned {
    sw_session_host::recorders::source_ref(&source.role, &source.stream)
}

impl Picked<'_> {
    /// The stream as `session.sources.list` names it.
    fn source_ref(&self) -> SourceRefOwned {
        sw_session_host::recorders::source_ref(&self.device.role, self.stream)
    }

    /// The stream as a source of a recording: the extent of its items from the lines the session set, the device it
    /// comes from as the bench last found it (TL-274).
    fn source<H: RecordHost>(&self, process: &H) -> DeviceSource {
        DeviceSource {
            role: self.device.role.clone(),
            api: self.device.api.clone(),
            hash: self.device.hash.clone(),
            stream: self.stream.clone(),
            extent: lines::extent(process.lines(), &self.device.role, &self.device.api, &self.stream.path),
            origin: crate::hub::origin(process, &self.device.role),
        }
    }
}

/// The sources a recording asks for: those named, or every one with `None`.
fn asked_for<'a>(devices: &'a [Streaming], sources: Option<&[SourceRefOwned]>) -> Result<Vec<Picked<'a>>, CaptureError> {
    sources.map_or_else(|| every(devices), |sources| named(devices, sources))
}

/// The sources named, each once.
fn named<'a>(devices: &'a [Streaming], sources: &[SourceRefOwned]) -> Result<Vec<Picked<'a>>, CaptureError> {
    let mut picked = Vec::with_capacity(sources.len());
    for (at, source) in sources.iter().enumerate() {
        if sources.iter().take(at).any(|earlier| earlier == source) {
            continue;
        }
        // A device can come as several: itself, and what it carries under an API of its own.
        let mut of_role = devices.iter().filter(|device| device.role == source.role.0.as_str()).peekable();
        if of_role.peek().is_none() {
            return Err(CaptureError::Lookup { lookup: LookupError::UnknownRole });
        }
        let named = of_role.find_map(|device| {
            let stream = device.streams.iter().find(|stream| stream.name == source.path.as_str())?;
            Some(Picked { device, stream })
        });
        let named = named.ok_or(CaptureError::Lookup { lookup: LookupError::UnknownSource })?;
        if named.stream.blocked.is_some() {
            return Err(CaptureError::NotRecordable);
        }
        picked.push(named);
    }
    Ok(picked)
}

/// Every stream that opens without arguments: a device has far more properties, and pins whose edges it could send,
/// than a recording asks for, so those are named.
fn every(devices: &[Streaming]) -> Result<Vec<Picked<'_>>, CaptureError> {
    let streams = devices.iter().flat_map(|device| device.streams.iter().map(move |stream| Picked { device, stream }));
    let picked: Vec<_> = streams
        .filter(|source| source.stream.blocked.is_none() && source.stream.feed == Feed::Stream && source.stream.arguments.is_empty())
        .collect();
    if picked.len() > RECORD_SOURCES_MAX {
        return Err(too_many(RECORD_SOURCES_MAX));
    }
    Ok(picked)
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

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::RoleOwned;
    use wire_weaver::slot::MountCell;
    use ww_api::prelude::DeserializeShrinkWrapOwned as _;
    use ww_self::ApiBundleOwned;

    /// What `pw0` streams under one of its APIs: one stream of `name`.
    fn of_one(name: &str) -> Streaming {
        let api = ApiBundleOwned::from_ww_bytes_owned(&sw_api::SCOPEWRIGHT_API_BUNDLE).expect("the bundle loads");
        Streaming {
            role: "pw0".to_owned(),
            device: Arc::new(MountCell::new()),
            mount: Arc::new(MountCell::new()),
            served: Vec::new(),
            api: Arc::new(api),
            hash: Vec::new(),
            streams: vec![DeviceStream { name: name.to_owned(), ..crate::sources::samples() }],
            clock: None,
            sound: None,
        }
    }

    fn source(role: &str, path: &str) -> SourceRefOwned {
        SourceRefOwned {
            role: RoleOwned(MaxLen::new(role.to_owned()).expect("short")),
            path: MaxLen::new(path.to_owned()).expect("short"),
        }
    }

    #[test]
    fn a_stream_is_found_in_each_api_of_its_role() {
        let devices = [of_one("rx"), of_one("samples")];
        let picked = named(&devices, &[source("pw0", "samples"), source("pw0", "rx")]).expect("both are there");
        let found: Vec<_> = picked.iter().map(|picked| picked.stream.name.as_str()).collect();
        assert_eq!(found, ["samples", "rx"]);
        assert!(core::ptr::eq(picked[0].device, &devices[1]), "with the device it was found in");

        let refused = |role, path| named(&devices, &[source(role, path)]).err();
        let lookup = |lookup| Some(CaptureError::Lookup { lookup });
        assert_eq!(refused("pw0", "tx"), lookup(LookupError::UnknownSource));
        assert_eq!(refused("pw1", "rx"), lookup(LookupError::UnknownRole));
    }
}
