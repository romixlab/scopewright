//! `session.logic.capture`: an analyzer armed, waited for and read out as a job (LA-1).
//!
//! The device is armed within the command, so what it refuses is the command's answer. The job then looks at its state,
//! reads the samples onto a run that nothing shows, and shows it as one entry of the caller. Stopped or failed, it has the
//! device drop the capture and takes back what it wrote.

use crate::analyzer::Analyzer;
use crate::failure::Failure;
use crate::host::{LogicHost, LogicSession};
use crate::in_use::Taken;
use crate::readout::{Readout, Way};
use std::sync::Arc;
use sw_actors::ProjectKey;
use sw_api_types::{LimitError, SessionTime, SourceRefOwned};
use sw_calls::Who;
use sw_capture::Tick;
use sw_devices::device_streams;
use sw_items::logic::{LogicLineOwned, LogicTakeOwned, LogicWayOwned};
use sw_jobs::{Ended, Host as _, Stop};
use sw_logic::check::{ConfigFault, LEVELS_MAX, check, levels_of};
use sw_logic::{ChunkFault, Lane, TakeWriter, rate, trigger};
use sw_recording::RecordedSession as _;
use sw_session::{Import, Joins};
use sw_session_api::{ChangeKind, JOBS_MAX, JobId, SessionError};
use sw_session_host::calls::{invalid, wrong_state};
use sw_session_host::device_clock::FollowedClock;
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{CaptureActual, CaptureConfigOwned, CaptureStatus, LaCapabilitiesOwned};
use ww_si::exact_units::Ratio64;
use ww_si::units::Sample;
use ww_si::{Bytes, Count, Index, Nanos, Permille, Second};

/// The name of a capture's task.
pub const TASK: &str = "sw-logic-capture";
/// The command, as a job names it.
const COMMAND: &str = "session.logic.capture";
/// The time between two looks at the state of an analyzer.
const LOOK_EVERY: Nanos<i64> = Nanos::new(50_000_000);
/// The bits a level is counted with before the capture is read: a change takes about a byte, and few samples are one.
const LEVEL_BITS: u64 = 2;

/// The phase while the analyzer waits for its trigger.
const ARMED: &str = "armed, waiting for the trigger";
/// The phase while the samples after the trigger are taken.
const TRIGGERED: &str = "triggered, sampling";
/// The phase while the samples come from the device.
const READING: &str = "reading out";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Captures as `config` says on the analyzer `source`, for the caller of `cx`: the job, once the analyzer is armed.
///
/// # Errors
///
/// When there is no such analyzer, it takes a capture already, or the settings do not fit it or a lane.
pub async fn capture<H: LogicHost>(process: &H, cx: &CallContext, source: SourceRefOwned, config: CaptureConfigOwned) -> Reply<JobId> {
    let (project, session) = process.fixed_of(cx)?;
    let who = session.who(cx)?;
    let analyzer = Analyzer::find(process, &source)?;
    let (can, way) = fitting(&analyzer, cx, &config).await?;
    let levels = levels_of(config.channels.len(), config.samples);
    session.make_room(Bytes::new(levels.get().saturating_mul(LEVEL_BITS).div_ceil(8))).await?;
    let taken = process.analyzers_in_use().take(&source).ok_or(CallError::Api(SessionError::AnalyzerBusy))?;
    session.still_holds(project)?;
    let ((job, stop), actual) = arm(&*session, (cx, &who), (&analyzer, &config)).await?;
    let task = Taking {
        session: Arc::clone(&session),
        project,
        who,
        cx: cx.clone(),
        analyzer,
        source,
        names: names(&config, &can),
        config,
        actual,
        way,
        job,
        stop,
        _taken: taken,
    };
    if let Err(error) = session.tasks().spawn(TASK, Box::pin(task.run())) {
        session.work().jobs().end(job, Ended::Failed(&format!("no task started: {error}")));
    }
    session.note(ChangeKind::Jobs);
    Ok(job)
}

/// What `analyzer` can do and the way it gives its samples, once `config` fits it.
async fn fitting(analyzer: &Analyzer, cx: &CallContext, config: &CaptureConfigOwned) -> Reply<(LaCapabilitiesOwned, Way)> {
    let can = analyzer.capabilities(cx).await?;
    check(config, &can).map_err(refused)?;
    let way = Way::of(&can).ok_or_else(|| wrong_state("the analyzer gives its samples in no known way"))?;
    Ok((can, way))
}

/// Starts the job of a capture and arms `analyzer` for it.
async fn arm<S: LogicSession>(
    session: &S,
    (cx, who): (&CallContext, &Who),
    (analyzer, config): (&Analyzer, &CaptureConfigOwned),
) -> Reply<((JobId, Stop), CaptureActual)> {
    let started = session.work().jobs().start(COMMAND, who.id, ARMED);
    let Ok((job, stop)) = started else {
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max: JOBS_MAX as u32 } }));
    };
    match analyzer.capture(cx, config).await {
        Ok(actual) => Ok(((job, stop), actual)),
        Err(error) => {
            // the caller has the answer; a job that never ran is not listed
            session.work().jobs().end(job, Ended::Cancelled);
            session.work().jobs().forget(job);
            Err(error)
        }
    }
}

/// `fault` as the answer of the command.
fn refused(fault: ConfigFault) -> CallError<SessionError> {
    match fault {
        ConfigFault::TooManyLevels { levels } => CallError::Api(SessionError::TooManyLevels { levels, levels_max: LEVELS_MAX }),
        fault => invalid(1, &fault.to_string()),
    }
}

/// The names of the channels of `config`, in its order.
fn names(config: &CaptureConfigOwned, can: &LaCapabilitiesOwned) -> Vec<String> {
    let name = |channel: usize| can.channels.get(channel).map(|info| info.name.as_str().to_owned());
    config.channels.iter().map(|channel| name(usize::from(channel.get())).unwrap_or_default()).collect()
}

/// A capture under way.
struct Taking<S> {
    session: Arc<S>,
    project: ProjectKey,
    who: Who,
    cx: CallContext,
    analyzer: Analyzer,
    source: SourceRefOwned,
    names: Vec<String>,
    config: CaptureConfigOwned,
    actual: CaptureActual,
    way: Way,
    job: JobId,
    stop: Stop,
    /// Holds the analyzer until the capture is over.
    _taken: Taken,
}

/// A capture the device finished.
struct Finished {
    t_first: Second,
    trigger_at: Option<Index<Sample, u32>>,
    samples: Count<Sample, u32>,
}

impl<S: LogicSession> Taking<S> {
    async fn run(self) {
        let ended = match self.take().await {
            Ok(()) => None,
            Err(failure) => {
                // a device that left has nothing to drop
                self.analyzer.abort(&self.cx).await.ok();
                Some(failure)
            }
        };
        let mut jobs = self.session.work().jobs();
        match &ended {
            None => jobs.end(self.job, Ended::Done),
            Some(Failure::Cancelled) => jobs.end(self.job, Ended::Cancelled),
            Some(failure) => jobs.end(self.job, Ended::Failed(&failure.to_string())),
        }
        drop(jobs);
        self.session.note(ChangeKind::Jobs);
    }

    async fn take(&self) -> Result<(), Failure> {
        let finished = self.finished().await?;
        let seen = self.session.clock().now();
        if finished.samples.get() == 0 {
            return Err(ChunkFault::Empty.into());
        }
        // more would be past the levels that were checked
        if finished.samples > self.actual.samples || finished.samples > self.config.samples {
            return Err(ChunkFault::More { samples: finished.samples }.into());
        }
        if finished.trigger_at.is_some_and(|at| at.get() >= finished.samples.get()) {
            return Err(Failure::Unknown("the device names a trigger outside the capture"));
        }
        let rate = rate::exact(self.actual.rate).ok_or(Failure::Unknown("the device names no rate"))?;
        let start = self.began(&finished, rate, seen).await;
        self.write(&finished, rate, start).await
    }

    /// Waits until the device finished the capture.
    async fn finished(&self) -> Result<Finished, Failure> {
        let mut told = ARMED;
        loop {
            if self.stop.asked() {
                return Err(Failure::Cancelled);
            }
            let phase = match self.analyzer.status(&self.cx).await.map_err(Failure::Device)? {
                CaptureStatus::Armed => ARMED,
                CaptureStatus::Triggered { .. } => TRIGGERED,
                CaptureStatus::Done { t_first, trigger_at, samples } => return Ok(Finished { t_first, trigger_at, samples }),
                CaptureStatus::Idle => return Err(Failure::Dropped),
                _ => return Err(Failure::Unknown("the analyzer is in a state of a newer version")),
            };
            if phase != told {
                told = phase;
                self.progress(0, phase);
            }
            let clock = self.session.clock();
            clock
                .sleep_until(SessionTime::new(Nanos::new(clock.now().raw().saturating_add(LOOK_EVERY.get()))))
                .await;
        }
    }

    /// When the first sample was taken: by the device's clock, or without one so that the last is taken when the end was
    /// `seen`.
    async fn began(&self, finished: &Finished, rate: Ratio64, seen: SessionTime) -> SessionTime {
        if let Some(at) = self.by_device_clock(finished.t_first).await {
            return at;
        }
        let (num, den) = rate::period(rate).map_or((0, 1), Ratio64::parts);
        let length = u128::from(finished.samples.get()) * u128::from(num) / u128::from(den.max(1));
        SessionTime::new(Nanos::new(seen.raw().saturating_sub(i64::try_from(length).unwrap_or(i64::MAX))))
    }

    /// The device's time `t` on the session's clock; `None` when the device tells no time.
    async fn by_device_clock(&self, t: Second) -> Option<SessionTime> {
        let device: Arc<dyn ByPath> = self.analyzer.device().clone();
        let path = device_streams(&*device, &self.cx).await.ok()?.clock?;
        let clock = FollowedClock::new(self.source.role.0.as_str(), &device, &path, self.session.clock());
        clock.read_anew(&self.cx).await;
        let clock = clock.now()?;
        #[expect(clippy::cast_possible_truncation, reason = "a float as an integer keeps to its range")]
        let after = t.to_f64_in(ww_si::Prefix::Nano).round() as i64;
        let at = clock.followed(Tick(clock.boot().0.saturating_add(after)));
        Some(SessionTime::new(Nanos::new(at.0)))
    }

    async fn write(&self, finished: &Finished, rate: Ratio64, start: SessionTime) -> Result<(), Failure> {
        let joins = Joins::Gathering;
        self.session.still_holds(self.project).map_err(Failure::Device)?;
        let (import, run) = self.session.tapes().begin_import(&joins, None, start).map_err(Failure::Tape)?;
        let lane = Lane {
            role: self.source.role.0.as_str(),
            analyzer: self.source.path.as_str(),
            channels: &self.config.channels,
            rate,
            start,
        };
        let session = Arc::clone(&self.session);
        let has_room = move |bytes: Bytes<u64>| session.free().is_none_or(|free| free >= bytes);
        let store = Arc::clone(import.captures().store());
        let mut writer = TakeWriter::begin((store, import.name()), run, &lane, has_room)?;
        self.progress(0, READING);
        let readout = Readout {
            analyzer: &self.analyzer,
            cx: &self.cx,
            way: self.way,
            layout: self.actual.layout,
            channels: self.config.channels.len(),
            samples: finished.samples,
        };
        let mut told = 0;
        let go = |next: Index<Sample, u32>| {
            if self.stop.asked() {
                return Err(Failure::Cancelled);
            }
            let done = u64::from(next.get()) * 1000 / u64::from(finished.samples.get());
            let done = u16::try_from(done).unwrap_or(1000);
            if done != told {
                told = done;
                self.progress(done, READING);
            }
            Ok(())
        };
        readout.write(&mut writer, go).await?;
        let arrived = writer.end(self.told(finished), finished.trigger_at).await?;
        let shown = self
            .session
            .edit_as(&self.who, |tapes, by| tapes.finish_import(by, import, (arrived, joins, Import::default())));
        let shown = shown.map_err(Failure::Item)?;
        self.session.note(ChangeKind::Entry(shown.entry));
        Ok(())
    }

    /// What the capture was set to, as its recording keeps it.
    fn told(&self, finished: &Finished) -> LogicTakeOwned {
        let line = |(channel, name): (&Index<_, u8>, &String)| LogicLineOwned { channel: *channel, name: cut(name) };
        let short = finished.samples < self.config.samples;
        let why = || cut(&format!("the device took {} of {} samples", finished.samples.get(), self.config.samples.get()));
        LogicTakeOwned {
            way: LogicWayOwned::Capture {
                samples: self.config.samples,
                pre_trigger: self.config.pre_trigger,
                trigger: cut(&trigger::told(&self.config.trigger, &self.names)),
            },
            lines: MaxLen::new(self.config.channels.iter().zip(&self.names).map(line).collect()).expect("as many as a capture has"),
            rate_asked: self.config.rate,
            rate: self.actual.rate,
            threshold: self.config.threshold,
            samples: Count::new(u64::from(finished.samples.get())),
            ended: short.then(why),
        }
    }

    fn progress(&self, done: u16, phase: &str) {
        self.session.work().jobs().progress(self.job, Permille::new(done), phase);
        self.session.note(ChangeKind::Jobs);
    }
}

/// `text` cut to `MAX` bytes, at a whole character.
fn cut<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text[..text.floor_char_boundary(MAX)].to_owned()).expect("cut to the length")
}
