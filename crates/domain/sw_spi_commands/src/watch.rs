//! `session.spi.watch`: what the monitor of a bus sees, as transfers on the bus's lane (SPI-2).
//!
//! The monitor is opened within the command, so what the device refuses is the command's answer. The job then writes each
//! frame as it comes. Cancelled, or when the device leaves, it closes the monitor and keeps what it recorded.

use crate::bus::{Bus, Frames};
use crate::failure::Failure;
use crate::frame::transfer;
use crate::place::Places;
use crate::track::Track;
use futures_lite::StreamExt as _;
use futures_lite::future::or;
use std::sync::Arc;
use sw_actors::ProjectKey;
use sw_api_types::{SessionSpan, SessionTime, SourceRefOwned, TimeRange};
use sw_calls::caller;
use sw_capture::Tick;
use sw_devices::device_streams;
use sw_items::spi::SPI_WORD_BITS_MAX;
use sw_jobs::{Ended, Host as _, Stop};
use sw_recording::{RecordHost, RecordedSession};
use sw_session_api::{ChangeKind, JOBS_MAX, JobId, SessionError};
use sw_session_host::calls::{invalid, too_many};
use sw_session_host::device_clock::{FollowedClock, follow};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, decode};
use wire_weaver::call::CallError;
use wire_weaver::stream::Positioned;
use ww_si::units::{Bit, Item};
use ww_si::{Count, Nanos, Permille, Second};
use ww_spi::{SpiFrameOwned, SpiMonitorConfig};

/// The name of a watch's task.
const TASK: &str = "sw-spi-watch";
/// The command, as a job names it.
const COMMAND: &str = "session.spi.watch";
/// The phase before the first transfer.
const WAITING: &str = "watching, transfers: 0";
/// The time between two looks whether the watch is to stop, and between two tellings of how much it recorded.
const LOOK_EVERY: SessionSpan = SessionSpan::new(100_000_000);

/// Watches the bus `source` as `config` says, for the caller of `cx`: the job, once the monitor is open. It runs until it
/// is cancelled.
///
/// # Errors
///
/// When there is no such bus, its device has no monitor on it, or refuses to watch it that way.
pub async fn watch<H: RecordHost>(
    process: &H,
    cx: &CallContext,
    source: SourceRefOwned,
    config: SpiMonitorConfig,
) -> Result<JobId, CallError<SessionError>> {
    let (project, session) = process.fixed_of(cx)?;
    let who = caller(process.actors(), cx)?;
    let word = Count::new(config.word.get());
    if !(1..=SPI_WORD_BITS_MAX.get()).contains(&word.get()) {
        return Err(invalid(1, &format!("a word has 1 to {} bits", SPI_WORD_BITS_MAX.get())));
    }
    let bus = Bus::find(process, &source)?;
    let frames = bus.watch(cx, &config).await?;
    session.still_holds(project)?;
    let started = session.work().jobs().start(COMMAND, who.id, WAITING);
    // the frames go with the refusal, which closes the monitor
    let (job, stop) = started.map_err(|_busy| too_many(JOBS_MAX))?;
    let mut cx = *cx;
    // the watch lives on after the call
    cx.deadline = None;
    let task = Watching {
        session: Arc::clone(&session),
        project,
        cx,
        source,
        word,
        frames,
        clock: None,
        places: Places::default(),
        stream: None,
        track: None,
        is_lost: false,
        seen: Count::new(0),
        told: Count::new(0),
        look_at: session.clock().now(),
        job,
        stop,
    };
    let device: Arc<dyn ByPath> = bus.device().clone();
    if let Err(error) = session.tasks().spawn(TASK, Box::pin(task.run(device))) {
        session.work().jobs().end(job, Ended::Failed(&format!("no task started: {error}")));
    }
    session.note(ChangeKind::Jobs);
    Ok(job)
}

/// A bus being watched.
struct Watching<S> {
    session: Arc<S>,
    project: ProjectKey,
    cx: CallContext,
    source: SourceRefOwned,
    /// The bits of a word.
    word: Count<Bit, u8>,
    /// What the monitor sends; dropped, it closes.
    frames: Frames,
    /// The device's clock, where it serves one.
    clock: Option<Arc<FollowedClock>>,
    places: Places,
    /// The session the stream is in.
    stream: Option<u32>,
    /// The lane, from the first transfer on.
    track: Option<Track>,
    /// Whether transfers were lost since the last one written.
    is_lost: bool,
    /// The transfers written, and how many of them the job told.
    seen: Count<Item, u64>,
    told: Count<Item, u64>,
    /// When the job looks again whether it is to stop.
    look_at: SessionTime,
    job: JobId,
    stop: Stop,
}

impl<S: RecordedSession> Watching<S> {
    /// Watches until it is stopped or fails, and ends the job.
    async fn run(mut self, device: Arc<dyn ByPath>) {
        self.clock = clock_of(&device, &self.cx, &self.source, &*self.session).await;
        let ended = loop {
            if let Err(failure) = self.step().await {
                break failure;
            }
        };
        let Self { session, frames, track, is_lost, job, .. } = self;
        // the monitor closes before the job tells that it ended
        drop(frames);
        let lost_until = is_lost.then(|| Tick(session.clock().now().raw()));
        let kept = track.map_or(Ok(()), |track| track.finish(&*session, lost_until));
        let ended = match (ended, kept) {
            // a cancel that lost the recording is no plain cancel
            (Failure::Cancelled, Err(failure)) => failure,
            (ended, _) => ended,
        };
        let mut jobs = session.work().jobs();
        match &ended {
            Failure::Cancelled => jobs.end(job, Ended::Cancelled),
            failure => jobs.end(job, Ended::Failed(&failure.to_string())),
        }
        drop(jobs);
        session.note(ChangeKind::Jobs);
    }

    /// Takes the next item of the monitor, or looks around once it is time to.
    async fn step(&mut self) -> Result<(), Failure> {
        let clock = Arc::clone(self.session.clock());
        if clock.now() >= self.look_at {
            self.look()?;
        }
        let due = self.look_at;
        let next = async { Some(self.frames.next().await) };
        let waited = async {
            clock.sleep_until(due).await;
            None
        };
        let item = or(next, waited).await;
        match item {
            None => Ok(()),
            Some(None) => Err(Failure::Ended),
            Some(Some(item)) => self.take(item.map_err(Failure::Device)?).await,
        }
    }

    /// Looks whether the watch goes on, and tells how much it recorded.
    fn look(&mut self) -> Result<(), Failure> {
        if self.stop.asked() {
            return Err(Failure::Cancelled);
        }
        if self.session.still_holds(self.project).is_err() {
            return Err(Failure::Closed);
        }
        if self.seen != self.told {
            self.told = self.seen;
            let phase = format!("watching, transfers: {}", self.seen.get());
            self.session.work().jobs().progress(self.job, Permille::new(0), &phase);
            self.session.note(ChangeKind::Jobs);
        }
        self.look_at = self.session.clock().now() + LOOK_EVERY;
        Ok(())
    }

    async fn take(&mut self, item: Positioned<Vec<u8>>) -> Result<(), Failure> {
        match item {
            Positioned::Session(session) => {
                let before = self.stream.replace(session.session);
                if before.is_some_and(|before| before != session.session) {
                    // what was on the bus between the two sessions is not known
                    self.is_lost = true;
                    self.restart().await;
                }
            }
            Positioned::Gap { .. } => self.is_lost = true,
            Positioned::Item { t, clock_epoch, value, .. } => {
                if clock_epoch.is_some() {
                    self.restart().await;
                }
                self.write(t.as_ref(), &value)?;
            }
            // a link that went down tells what it lost as a gap or a new session
            _ => {}
        }
        Ok(())
    }

    /// The device's clock started anew: it is read again, and the next frame is placed by it.
    async fn restart(&mut self) {
        self.places.restart();
        if let Some(clock) = &self.clock {
            clock.read_anew(&self.cx).await;
        }
    }

    /// Writes the frame `value` that began at the device's time `head`.
    fn write(&mut self, head: Option<&Second>, value: &[u8]) -> Result<(), Failure> {
        let frame: SpiFrameOwned = decode(value).map_err(Failure::Frame)?;
        let arrived = Tick(self.session.clock().now().raw());
        let device = self.clock.as_ref().and_then(|clock| clock.now());
        let at = self.places.place(device, (head, &frame.end), arrived);
        let track = match &mut self.track {
            Some(track) => track,
            None => {
                // a track says nothing of the time before its first item
                self.is_lost = false;
                self.track.insert(Track::begin(&*self.session, &self.source, at.start)?)
            }
        };
        track.push(&transfer(&frame, self.word, at), at, self.is_lost)?;
        // the session folds those that follow one another fast
        let range = TimeRange { start: session_time(at.start), end: session_time(at.end) };
        self.session.note(ChangeKind::Items { track: track.named(), range, added: Count::new(1) });
        self.is_lost = false;
        self.seen = Count::new(self.seen.get().saturating_add(1));
        Ok(())
    }
}

/// The tick `at` of the session as its commands tell it.
const fn session_time(at: Tick) -> SessionTime {
    SessionTime::new(Nanos::new(at.0))
}

/// The clock of `device`, the one of `source`, read and followed from now on; `None` for a device without one.
async fn clock_of<S: RecordedSession>(
    device: &Arc<dyn ByPath>,
    cx: &CallContext,
    source: &SourceRefOwned,
    session: &S,
) -> Option<Arc<FollowedClock>> {
    let path = device_streams(&**device, cx).await.ok()?.clock?;
    let clock = Arc::new(FollowedClock::new(source.role.0.as_str(), device, &path, session.clock()));
    clock.read_anew(cx).await;
    follow(&clock, *cx, &**session.tasks());
    Some(clock)
}
