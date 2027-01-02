//! `session.logic.stream`: the channels of an analyzer recorded as a job until it is stopped (LA-2).
//!
//! The stream is opened within the command, so what the device refuses is the command's answer. The job then writes what
//! comes onto a run that shows while it grows. However it ends, the run stays, and its mark says why unless it was stopped.

use crate::analyzer::Analyzer;
use crate::host::{LogicHost, LogicSession};
use crate::in_use::Taken;
use core::fmt;
use core::future::poll_fn;
use core::task::Poll;
use std::sync::Arc;
use sw_actors::ProjectKey;
use sw_api_types::{ActorId, LookupError, RoleOwned, SessionTime, SourceRefOwned};
use sw_capture::{Captures, Tick};
use sw_clock::DeviceClock;
use sw_devices::device_streams;
use sw_items::logic::{LogicLineOwned, LogicTakeOwned, LogicWayOwned};
use sw_jobs::{Ended, Host as _, Stop};
use sw_logic::port::{ANALYZER_TRAIT, STREAM_TRAIT, StreamItem, beside, stream_item_path};
use sw_logic::stream::{StreamError, StreamFault, StreamLevels, StreamRun, StreamWriter, check, length, sustained};
use sw_logic::{Lane, rate};
use sw_recording::RecordedSession as _;
use sw_session::{Joins, Recorded, TapeError};
use sw_session_api::{ChangeKind, JOBS_MAX, JobId, SessionError};
use sw_session_host::Clock;
use sw_session_host::calls::{cut, invalid, too_many, wrong_state};
use sw_session_host::device_clock::FollowedClock;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, decode, encode};
use wire_weaver::call::{CallError, Error, ErrorKind, ItemStream};
use wire_weaver::slot::{BuiltFor, MountBackend};
use wire_weaver::stream::Positioned;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{LaCapabilitiesOwned, LaError, StreamActual, StreamCapabilitiesOwned, StreamChunkOwned, StreamConfigOwned};
use ww_self::ApiBundleOwned;
use ww_si::exact_units::Ratio64;
use ww_si::units::{Item, Sample};
use ww_si::{Bytes, Count, Nanos, Permille, Second};

/// The name of a stream's task.
const TASK: &str = "sw-logic-stream";
/// The command, as a job names it.
const COMMAND: &str = "session.logic.stream";
/// The phase while samples come.
const RECORDING: &str = "recording";
/// What an analyzer whose device is away is refused with.
const AWAY: &str = "the device of this analyzer is not connected";

/// The time between two looks at the disk, the project and whether the job is to stop.
const LOOK_EVERY: Nanos<i64> = Nanos::new(50_000_000);
/// The free bytes a stream leaves on the disk: it ends before it takes them. In [LOOK_EVERY] it writes about 3 MB.
const DISK_KEPT: Bytes<u64> = Bytes::new(1 << 30);
/// The room a stream asks for at a time.
const ROOM: Bytes<u64> = Bytes::new(16 << 20);
/// The levels that fit [ROOM] where each of them is a change, at a byte each. Most are none and take nothing.
const ROOM_LEVELS: Count<Item, u64> = Count::new(1 << 24);
/// How far the device's time of the first chunk may lie from its arrival. A device may count its times from another
/// moment than its clock does; they place nothing then.
const NEAR: Nanos<u64> = Nanos::new(1_000_000_000);
/// Most stretches of levels written before other tasks have their turn.
const TURN_MAX: usize = 64;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;
/// The chunks of an open stream, as their bytes.
type Chunks = ItemStream<Positioned<Vec<u8>>>;

/// Streams the channels `config` names of the analyzer `source`, for the caller of `cx`: the job, once the stream is open.
///
/// # Errors
///
/// When there is no such analyzer, it does not stream, it is in use, the settings do not fit it or are more than is recorded
/// as fast as it comes, or the disk is nearly full.
pub async fn stream<H: LogicHost>(process: &H, cx: &CallContext, source: SourceRefOwned, config: StreamConfigOwned) -> Reply<JobId> {
    let (project, session) = process.fixed_of(cx)?;
    let who = session.who(cx)?;
    let streamer = Streamer::find(process, &source)?;
    let names = streamer.checked(cx, &config).await?;
    first_room(&session).await?;
    let taken = process.analyzers_in_use().take(&streamer.named);
    let taken = taken.ok_or(CallError::Api(SessionError::AnalyzerBusy))?;
    let clock = streamer.clock(cx, session.clock()).await;
    session.still_holds(project)?;
    let captures = session.tapes().captures().clone();
    let (job, stop, opened) = begin_job(&*session, who.id, streamer.open(cx, &config)).await?;
    let task = Streaming {
        session: Arc::clone(&session),
        project,
        captures,
        named: streamer.named,
        names,
        config,
        actual: opened.actual,
        rate: opened.rate,
        levels: opened.levels,
        clock,
        job,
        stop,
        start: None,
        epoch: None,
        losses: 0,
        losses_told: 0,
        room_asked: ROOM_LEVELS.get(),
        _taken: taken,
    };
    if let Err(error) = session.tasks().spawn(TASK, Box::pin(task.run(opened.chunks))) {
        session.work().jobs().end(job, Ended::Failed(&format!("no task started: {error}")));
    }
    session.note(ChangeKind::Jobs);
    Ok(job)
}

/// Makes the first room for a stream of `session`, on its disk and in its memory.
async fn first_room<S: LogicSession>(session: &Arc<S>) -> Reply<()> {
    if session.free().is_some_and(|free| free < DISK_KEPT) {
        return Err(wrong_state("the disk has less than 1 GiB free"));
    }
    session.make_room(ROOM).await
}

/// Starts a job of `actor` in `session` for the stream that `opening` opens.
async fn begin_job<S: LogicSession>(
    session: &S,
    actor: ActorId,
    opening: impl Future<Output = Reply<Opened>>,
) -> Reply<(JobId, Stop, Opened)> {
    let started = session.work().jobs().start(COMMAND, actor, RECORDING);
    let Ok((job, stop)) = started else { return Err(too_many(JOBS_MAX)) };
    match opening.await {
        Ok(opened) => Ok((job, stop, opened)),
        Err(error) => {
            // the caller has the answer; a job that never ran is not listed
            session.work().jobs().end(job, Ended::Cancelled);
            session.work().jobs().forget(job);
            Err(error)
        }
    }
}

/// The names of the channels of `config`, in its order; numbers where the device has no `analyzer` that names them.
fn names(config: &StreamConfigOwned, analyzer: Option<&LaCapabilitiesOwned>) -> Vec<String> {
    let known = |channel: u8| Some(analyzer?.channels.get(usize::from(channel))?.name.as_str().to_owned());
    let name = |channel: u8| known(channel).unwrap_or_else(|| format!("channel {channel}"));
    config.channels.iter().map(|channel| name(channel.get())).collect()
}

fn unknown(lookup: LookupError) -> CallError<SessionError> {
    CallError::Api(SessionError::Lookup { lookup })
}

/// The stream of an analyzer of a mounted device.
struct Streamer {
    /// The device; a call after it left fails, and never goes to the next one in its slot.
    device: Arc<dyn MountBackend>,
    /// The API the paths were found in: the device takes a call for no other.
    built_for: BuiltFor,
    api: Arc<ApiBundleOwned>,
    /// Where the stream lies.
    at: Vec<u32>,
    /// The analyzer beside it, which names the channels.
    analyzer: Option<Analyzer>,
    /// The analyzer, or the stream where there is none: what its lane is named by, and what is in use. So a capture and a
    /// stream of the same channels share a lane, and never run at once.
    named: SourceRefOwned,
}

/// A stream the device opened.
struct Opened {
    actual: StreamActual,
    rate: Ratio64,
    levels: StreamLevels,
    chunks: Chunks,
}

impl Streamer {
    /// The stream of the analyzer that `source` names by either of its traits.
    fn find<H: LogicHost>(process: &H, source: &SourceRefOwned) -> Reply<Self> {
        let slot = process.devices().mounted().into_iter().find(|(role, _)| role == source.role.0.as_str());
        let (_, mount) = slot.ok_or_else(|| unknown(LookupError::UnknownRole))?;
        let device = mount.backend().ok_or_else(|| wrong_state(AWAY))?;
        // the tag before the API: of one that changes in between, the paths are refused
        let built_for = device.api_tag().map_or(BuiltFor::Untagged, BuiltFor::Api);
        let api = device.api().ok_or_else(|| wrong_state(AWAY))?;
        let given = sw_tree::Path::parse(source.path.as_str(), &api).map(|at| at.wire()).ok();
        let given = given.ok_or_else(|| unknown(LookupError::UnknownSource))?;
        let analyzer_at = beside(&api, &given, ANALYZER_TRAIT);
        let Some(at) = beside(&api, &given, STREAM_TRAIT) else {
            return Err(match analyzer_at {
                Some(_) => Error::unimplemented("this analyzer does not stream: take a capture").into(),
                None => unknown(LookupError::UnknownSource),
            });
        };
        let beside_it = analyzer_at.filter(|at| *at != given);
        let named = beside_it.and_then(|at| source_at(&api, &at, &source.role)).unwrap_or_else(|| source.clone());
        Ok(Self {
            analyzer: Analyzer::find(process, &named).ok(),
            device,
            built_for,
            api,
            at,
            named,
        })
    }

    async fn request(&self, cx: &CallContext, item: StreamItem, op: PathOp) -> Result<PathAnswer, Error> {
        let path = stream_item_path(&self.api, &self.at, item);
        let path = path.ok_or_else(|| Error::unimplemented(format!("the analyzer has no {}", item.name())))?;
        self.device.request_for(cx, self.built_for, &path, op).await
    }

    /// What it can do.
    async fn capabilities(&self, cx: &CallContext) -> Reply<StreamCapabilitiesOwned> {
        let answer = self.request(cx, StreamItem::Capabilities, PathOp::Call(Vec::new())).await;
        // an index past the end of an array of analyzers
        let answer = answer.map_err(|error| match error.kind() {
            ErrorKind::Unimplemented => unknown(LookupError::UnknownSource),
            _ => error.into(),
        })?;
        Ok(decode(&answer.into_bytes()?)?)
    }

    /// The names of the channels of `config`, once it is checked that the analyzer can do what `config` asks for.
    async fn checked(&self, cx: &CallContext, config: &StreamConfigOwned) -> Reply<Vec<String>> {
        let can = self.capabilities(cx).await?;
        let analyzer = match &self.analyzer {
            Some(analyzer) => Some(analyzer.capabilities(cx).await?),
            None => None,
        };
        check(config, analyzer.as_ref(), &can).map_err(|refusal| invalid(1, &refusal.to_string()))?;
        Ok(names(config, analyzer.as_ref()))
    }

    /// Opens it with `config`. What the device made of it is checked again, as it may set another rate.
    async fn open(&self, cx: &CallContext, config: &StreamConfigOwned) -> Reply<Opened> {
        let answer = self.request(cx, StreamItem::Data, PathOp::Open(encode(config)?)).await?;
        let (opened, chunks) = counted(answer)?;
        let actual = decode::<Result<StreamActual, LaError>>(&opened)?;
        let actual = actual.map_err(|error| invalid(1, &format!("the analyzer says: {error}")))?;
        let chunks = chunks.ok_or_else(|| wrong_state("the analyzer opened no stream"))?;
        let channels = config.channels.len();
        let rate = rate::exact(actual.rate).ok_or_else(|| wrong_state("the analyzer names no rate"))?;
        sustained(channels, actual.rate).map_err(|refusal| wrong_state(&refusal.to_string()))?;
        let levels = StreamLevels::new(config.encoding, actual.layout, channels);
        let levels = levels.map_err(|fault| wrong_state(&fault.to_string()))?;
        Ok(Opened { actual, rate, levels, chunks })
    }

    /// The device's clock on that of the session, `host`; `None` when the device tells no time.
    async fn clock(&self, cx: &CallContext, host: &Arc<dyn Clock>) -> Option<DeviceClock> {
        let device: Arc<dyn ByPath> = self.device.clone();
        let path = device_streams(&*device, cx).await.ok()?.clock?;
        let clock = FollowedClock::new(self.named.role.0.as_str(), &device, &path, host);
        clock.read_anew(cx).await;
        clock.now()
    }
}

/// What the device says of the stream it was asked to open, and its chunks: none of one it refused.
fn counted(answer: PathAnswer) -> Reply<(Vec<u8>, Option<Chunks>)> {
    match answer {
        PathAnswer::Positioned { opened, items } => Ok((opened, Some(items))),
        PathAnswer::Bytes(refused) => Ok((refused, None)),
        _ => Err(wrong_state("the analyzer opened no counted stream")),
    }
}

/// The item path `at` of the device `role` by its names.
fn source_at(api: &ApiBundleOwned, at: &[u32], role: &RoleOwned) -> Option<SourceRefOwned> {
    let chain = api.item_chain(at)?;
    let path = chain.iter().fold(sw_tree::Path::root(), |path, (item, index)| {
        let path = path.item(item.id.0);
        match index {
            Some(index) => path.index(*index),
            None => path,
        }
    });
    let path = MaxLen::new(path.named(api).ok()?).ok()?;
    Some(SourceRefOwned { role: role.clone(), path })
}

/// How a stream ended.
#[derive(Debug)]
enum End {
    /// A person or an agent stopped it: its normal end.
    Stopped,
    /// The device left, for this error where there is one.
    Left(Option<Error>),
    /// The device started anew, and with it the numbers of its samples.
    Restarted,
    /// A chunk is of no known form.
    Unread(Error),
    /// A chunk does not follow the others.
    Fault(StreamFault),
    /// The samples were not stored.
    Write(StreamError),
    /// The disk is nearly full.
    Disk,
    /// The memory is full, and the session has no disk.
    Memory(CallError<SessionError>),
    /// The session holds another project.
    Moved,
}

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stopped => f.write_str("stopped"),
            Self::Left(None) => f.write_str("the device disconnected"),
            Self::Left(Some(error)) => write!(f, "the device disconnected: {error}"),
            Self::Restarted => f.write_str("the device restarted"),
            Self::Unread(error) => write!(f, "the device gave a chunk that does not read: {error}"),
            Self::Fault(fault) => write!(f, "{fault}"),
            Self::Write(error) => write!(f, "{error}"),
            Self::Disk => f.write_str("the disk has less than 1 GiB free"),
            Self::Memory(error) => write!(f, "no room for more: {error}"),
            Self::Moved => f.write_str("its project was closed"),
        }
    }
}

impl From<StreamFault> for End {
    fn from(fault: StreamFault) -> Self {
        Self::Fault(fault)
    }
}

impl From<StreamError> for End {
    fn from(error: StreamError) -> Self {
        Self::Write(error)
    }
}

/// A stream under way.
struct Streaming<S> {
    session: Arc<S>,
    project: ProjectKey,
    /// The captures of that project.
    captures: Captures,
    named: SourceRefOwned,
    names: Vec<String>,
    config: StreamConfigOwned,
    actual: StreamActual,
    rate: Ratio64,
    levels: StreamLevels,
    clock: Option<DeviceClock>,
    job: JobId,
    stop: Stop,
    /// When the first sample was taken; `None` before the first chunk.
    start: Option<SessionTime>,
    /// The session of the counted stream.
    epoch: Option<u32>,
    /// How often data was lost, and how often its phase says so.
    losses: u64,
    losses_told: u64,
    /// The levels there was asked room for.
    room_asked: u64,
    /// Holds the analyzer until the stream is over.
    _taken: Taken,
}

impl<S: LogicSession> Streaming<S> {
    async fn run(mut self, mut chunks: Chunks) {
        let mut writer = None;
        let Err(end) = self.record(&mut chunks, &mut writer).await;
        // the device stops sending
        drop(chunks);
        let kept = writer.is_some();
        let why = self.finish(writer, &end);
        let mut jobs = self.session.work().jobs();
        match &why {
            Some(why) => jobs.end(self.job, Ended::Failed(why)),
            None if kept => jobs.end(self.job, Ended::Done),
            // stopped before a sample came: there is no recording
            None => jobs.end(self.job, Ended::Cancelled),
        }
        drop(jobs);
        self.session.note(ChangeKind::Jobs);
    }

    /// Writes what comes until it ends, which the error says.
    async fn record(&mut self, chunks: &mut Chunks, writer: &mut Option<StreamWriter>) -> Result<core::convert::Infallible, End> {
        let mut turn = 0;
        loop {
            let look_at = self.session.clock().now().raw().saturating_add(LOOK_EVERY.get());
            let mut look = self.session.clock().sleep_until(SessionTime::new(Nanos::new(look_at)));
            loop {
                let came = poll_fn(|cx| {
                    if let Poll::Ready(item) = chunks.as_mut().poll_next(cx) {
                        return Poll::Ready(Some(item));
                    }
                    look.as_mut().poll(cx).map(|()| None)
                });
                let Some(item) = came.await else { break };
                if self.stop.asked() {
                    return Err(End::Stopped);
                }
                if self.takes(item)? {
                    self.write(writer, &mut turn).await?;
                }
                // chunks that always wait would never let the timer have its turn
                if self.session.clock().now().raw() >= look_at {
                    break;
                }
                rest(&mut turn).await;
            }
            self.look(writer.is_some())?;
        }
    }

    /// Takes what came of the stream; whether it was a chunk.
    fn takes(&mut self, item: Option<Result<Positioned<Vec<u8>>, Error>>) -> Result<bool, End> {
        let item = item.ok_or(End::Left(None))?.map_err(|error| End::Left(Some(error)))?;
        match item {
            Positioned::Item { clock_epoch: Some(_), .. } if self.start.is_some() => Err(End::Restarted),
            Positioned::Item { t, value, .. } => self.takes_chunk(&value, t).map(|()| true),
            Positioned::Gap { units, .. } => {
                self.levels.lost(Count::new(units));
                self.losses += u64::from(self.start.is_some());
                Ok(false)
            }
            Positioned::Session(session) => self.follows(session.session).map(|()| false),
            Positioned::Disconnected => Err(End::Left(None)),
            _ => Ok(false),
        }
    }

    /// Takes the chunk of the bytes `value`, whose first sample the device took at its time `t`.
    fn takes_chunk(&mut self, value: &[u8], t: Option<Second>) -> Result<(), End> {
        let arrived = self.session.clock().now();
        let chunk: StreamChunkOwned = decode(value).map_err(End::Unread)?;
        self.levels.take(&chunk)?;
        if self.start.is_none() {
            self.start = Some(self.began(&chunk, t, arrived));
        }
        Ok(())
    }

    /// Notes the `session` of the counted stream; another one than before is of a device that started anew.
    fn follows(&mut self, session: u32) -> Result<(), End> {
        let known = self.epoch.replace(session);
        if known.is_some_and(|known| known != session) {
            return Err(End::Restarted);
        }
        Ok(())
    }

    /// When the first sample was taken, that of `chunk`: at the device's time `t`, or without one so that the last sample
    /// of the chunk is taken when it `arrived`.
    fn began(&self, chunk: &StreamChunkOwned, t: Option<Second>, arrived: SessionTime) -> SessionTime {
        let samples = match chunk {
            StreamChunkOwned::Raw(chunk) => chunk.samples.get(),
            StreamChunkOwned::Transitions(chunk) => chunk.scanned_to.get().wrapping_sub(chunk.from.get()),
            _ => 0,
        };
        let lasted = length(self.rate, Count::<Sample, u64>::new(u64::from(samples)));
        let by_arrival = arrived.raw().saturating_sub(lasted.get());
        let by_device = self.by_device_clock(t).filter(|at| at.abs_diff(by_arrival) <= NEAR.get());
        SessionTime::new(Nanos::new(by_device.unwrap_or(by_arrival)))
    }

    /// The device's time `t` on the session's clock, in nanoseconds; `None` when the device tells no time.
    fn by_device_clock(&self, t: Option<Second>) -> Option<i64> {
        let (clock, t) = (self.clock.as_ref()?, t?);
        #[expect(clippy::cast_possible_truncation, reason = "a float as an integer keeps to its range")]
        let after = t.to_f64_in(ww_si::Prefix::Nano).round() as i64;
        Some(clock.followed(Tick(clock.boot().0.saturating_add(after))).0)
    }

    /// Writes the levels that are known of all channels.
    async fn write(&mut self, writer: &mut Option<StreamWriter>, turn: &mut usize) -> Result<(), End> {
        let mut levels = Vec::new();
        while let Some(first) = self.levels.levels(&mut levels) {
            if self.stop.asked() {
                return Err(End::Stopped);
            }
            let writer = match writer {
                Some(writer) => writer,
                None => writer.insert(self.begin()?),
            };
            writer.push(first, &levels)?;
            let written = writer.written().get().saturating_mul(self.names.len() as u64);
            if written >= self.room_asked {
                self.room_asked = written.saturating_add(ROOM_LEVELS.get());
                self.session.make_room(ROOM).await.map_err(End::Memory)?;
                self.has_disk()?;
            }
            rest(turn).await;
        }
        Ok(())
    }

    /// Begins the recording, which shows from then on.
    fn begin(&self) -> Result<StreamWriter, End> {
        self.session.still_holds(self.project).map_err(|_closed| End::Moved)?;
        let nonce = self.session.tapes().take_nonce();
        let lane = Lane {
            role: self.named.role.0.as_str(),
            analyzer: self.named.path.as_str(),
            channels: &self.config.channels,
            rate: self.rate,
            start: self.start.unwrap_or_else(|| self.session.clock().now()),
        };
        Ok(StreamWriter::begin(&self.captures, nonce, &lane)?)
    }

    /// Looks whether it is to go on, and tells how it is.
    fn look(&mut self, is_shown: bool) -> Result<(), End> {
        if self.stop.asked() {
            return Err(End::Stopped);
        }
        self.session.still_holds(self.project).map_err(|_closed| End::Moved)?;
        self.has_disk()?;
        if is_shown && self.losses != self.losses_told {
            self.losses_told = self.losses;
            let phase = format!("{RECORDING}, losses so far: {}", self.losses);
            self.session.work().jobs().progress(self.job, Permille::new(0), &phase);
            self.session.note(ChangeKind::Jobs);
        }
        Ok(())
    }

    fn has_disk(&self) -> Result<(), End> {
        if self.session.free().is_some_and(|free| free < DISK_KEPT) {
            return Err(End::Disk);
        }
        Ok(())
    }

    /// Ends the recording and puts it on a tape. Why it is not what was asked for; `None` for one that was stopped.
    fn finish(&self, writer: Option<StreamWriter>, end: &End) -> Option<String> {
        let why = (!matches!(end, End::Stopped)).then(|| end.to_string());
        let Some(writer) = writer else { return why };
        let take = self.told(&writer, why.as_deref());
        let (run, closed) = writer.end(take);
        let closed = closed.map_err(|error| error.to_string());
        let placed = self
            .place(&run)
            .map_err(|error| error.map_or_else(|| End::Moved.to_string(), |error| error.to_string()));
        // the first reason led to the others
        why.or(closed.err()).or(placed.err())
    }

    /// Puts the run on the tape being gathered, as a recording is. The error is `None` when its project was closed.
    fn place(&self, run: &StreamRun) -> Result<(), Option<TapeError>> {
        if !Arc::ptr_eq(self.session.tapes().captures().store(), self.captures.store()) {
            return Err(None);
        }
        let recorded = Recorded {
            run: run.run,
            tracks: &run.tracks,
            clock: run.clock,
            span: run.span,
        };
        let placed = self.session.change_tapes(|tapes| tapes.add_recorded(recorded, Joins::Gathering, None));
        // with it on no tape, the recording is offered as one of its own; its open end would hide what is recorded next
        let withdrawn = self.captures.withdraw(run.open, &run.tracks).map_err(TapeError::Capture);
        placed.map(drop).and(withdrawn).map_err(Some)
    }

    /// What the stream was set to, as its recording keeps it.
    fn told(&self, writer: &StreamWriter, why: Option<&str>) -> LogicTakeOwned {
        let line = |(channel, name): (&ww_si::Index<_, u8>, &String)| LogicLineOwned { channel: *channel, name: fit(name) };
        LogicTakeOwned {
            way: LogicWayOwned::Stream,
            lines: MaxLen::new(self.config.channels.iter().zip(&self.names).map(line).collect()).expect("as many as a stream has"),
            rate_asked: self.config.rate,
            rate: self.actual.rate,
            threshold: self.config.threshold,
            samples: writer.written(),
            ended: why.map(fit),
        }
    }
}

/// `text` cut to `MAX` bytes, at a whole character.
fn fit<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(cut(text, MAX).to_owned()).expect("cut to the length")
}

/// Lets other tasks have their turn once in [TURN_MAX] calls.
async fn rest(turn: &mut usize) {
    *turn += 1;
    let mut waits = turn.is_multiple_of(TURN_MAX);
    poll_fn(|cx| {
        if core::mem::take(&mut waits) {
            cx.waker().wake_by_ref();
            return Poll::Pending;
        }
        Poll::Ready(())
    })
    .await;
}
