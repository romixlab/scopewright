//! A sound file read into the session as a job (FILE-2): its run is begun at once, its samples written by a task
//! outside the tapes' lock, and the run joins its tape once the file is read.
//!
//! A session asked to spill first moves its data to disk before the samples go in, so RAM holds only the store's
//! pieces in flight. `session.jobs.cancel` stops the read between blocks; a read cancelled or failed drops its run.

use crate::calls::{connection, tape_error};
use crate::marks;
use crate::sound::{Found, NOT_OPENED};
use crate::state::Session;
use core::ops::ControlFlow;
use std::sync::Arc;
use sw_api_types::{ActorId, LimitError, RunId, SessionTime, TAPE_NAME_MAX, TrackId};
use sw_capture::Tick;
use sw_items::tape::FILE_NAME_MAX;
use sw_jobs::{Ended, Stop};
use sw_session::{FileRun, Joins};
use sw_session_api::{ChangeKind, JOBS_MAX, JobId, SessionError};
use sw_sound::{SoundError, Stored};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::prefix::Milli;
use ww_si::units::Ratio;
use ww_si::units::Sample;
use ww_si::{Count, Fixed, Nanos, Permille, Range};

/// The name of a read's task.
const TASK: &str = "sw-sound-read";
/// The job's phase while the session spills to disk.
const SPILLING: &str = "spilling";
/// The job's phase while the file is read.
const READING: &str = "reading";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// A sound file to read into the session, and where it goes.
pub(crate) struct Plan {
    /// The file, its header read.
    pub(crate) found: Found,
    /// The name of its track: its file's, or the earlier file's whose track it is a layer of.
    pub(crate) name: MaxLen<String, TAPE_NAME_MAX>,
    /// Its file's name, which its run keeps (FILE-4).
    pub(crate) file: MaxLen<String, FILE_NAME_MAX>,
    /// The track of an earlier file it is a layer of (FILE-4).
    pub(crate) layer: Option<TrackId>,
    /// The tape its run joins.
    pub(crate) joins: Joins,
    /// Where its first sample goes.
    pub(crate) start: SessionTime,
    /// How its track stores a sample: as the file does, or as the track it is a layer of (FILE-4).
    pub(crate) stored: Stored,
    /// Whether the session spills to disk before the samples go in.
    pub(crate) spill_first: bool,
    /// The command that asked for it, the job's path.
    pub(crate) command: &'static str,
}

/// Begins the run of `plan`'s file in `session` and starts the job that reads it.
///
/// # Errors
///
/// [SessionError::Limit] when every job of the session runs; the tapes' errors when there is no room for the run.
pub(crate) fn start(session: &Arc<Session>, cx: &CallContext, plan: Plan) -> Reply<(JobId, RunId)> {
    let me = session.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let source = sw_sound::source_item(&sw_sound::source(&plan.found.sound)).map_err(|e| Error::internal(e.to_string()))?;
    let mut run = session.tapes().begin_file(&plan.joins, Some(source)).map_err(tape_error)?;
    run.name(plan.file.clone());
    if let Some(track) = plan.layer {
        run.layer_of(track);
    }
    let id = run.capture().id();
    let phase = if plan.spill_first { SPILLING } else { READING };
    let started = session.work.jobs().start(plan.command, me.id, phase);
    let run = Unjoined(Some(run));
    let Ok((job, stop)) = started else {
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max: JOBS_MAX as u32 } }));
    };
    let task = Arc::clone(session);
    let shared = stop.clone();
    let work = Box::pin(async move {
        if !plan.spill_first || spilled(&task, (job, &shared)).await {
            read(&task, (plan, me.id), run, (job, &shared));
        }
    });
    if let Err(error) = session.tasks.spawn(TASK, work) {
        // The work was dropped with its run, which the store dropped then.
        marks::sound_failed(NOT_OPENED, &error);
        session.work.jobs().end(job, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
    Ok((job, id))
}

/// Spills `session` to disk before the job's samples go in, unless the job was cancelled; whether the read goes on.
async fn spilled(session: &Arc<Session>, (job, stop): (JobId, &Stop)) -> bool {
    if stop.asked() {
        return true;
    }
    if let Err(error) = crate::memory::spill(session, sw_session_api::SpillWhy::Opened).await {
        marks::sound_failed(NOT_OPENED, &error);
        end(session, job, Ended::Failed(&error.to_string()));
        return false;
    }
    progress(session, job, Permille::new(0), READING);
    true
}

/// Runs the job of `actor`: writes the file's samples on `run`, adds the run to its tape, and computes the analyses of
/// the lanes it lies on (TL-244).
fn read(session: &Arc<Session>, (plan, actor): (Plan, ActorId), mut run: Unjoined, (job, stop): (JobId, &Stop)) {
    let Plan { found, name, joins, start, stored, .. } = plan;
    let Found { mut sound, .. } = found;
    let total = sw_sound::samples(&sound);
    let mut told = None;
    let mut pace = |written: Count<Sample, u64>| {
        if stop.asked() {
            return ControlFlow::Break(());
        }
        let done = permille(written, total);
        if told != Some(done) {
            told = Some(done);
            progress(session, job, done.unbounded(), READING);
        }
        ControlFlow::Continue(())
    };
    let capture = run.0.as_mut().expect("held until it joins its tape").capture();
    let written = sw_sound::write_paced(capture, &mut sound, (&name, Tick(start.raw()), stored), &mut pace);
    let opened = match written {
        Ok(opened) => opened,
        Err(SoundError::Stopped) => return end(session, job, Ended::Cancelled),
        Err(error) => {
            marks::sound_failed(NOT_OPENED, &error);
            return end(session, job, Ended::Failed(&error.to_string()));
        }
    };
    let span = (start, SessionTime::new(Nanos::new(opened.span.end().0)));
    let run = run.0.take().expect("held until it joins its tape");
    match session.change_tapes(|tapes| tapes.add_file(run, joins, span)) {
        Ok(_) => {
            sw_jobs::fill(session, actor);
            end(session, job, Ended::Done);
        }
        Err(error) => {
            marks::sound_failed(NOT_OPENED, &error);
            end(session, job, Ended::Failed(&error.to_string()));
        }
    }
}

/// How much of a job is done, in thousandths: 0 to 1000.
type Done = Fixed<Ratio, Milli, u16, Range<0, 1000>>;

/// How much of `total` samples `written` is, in thousandths; none while the file does not say its length.
fn permille(written: Count<Sample, u64>, total: Option<Count<Sample, u64>>) -> Done {
    let Some(total) = total.filter(|total| total.get() > 0) else {
        return Done::bounded(0);
    };
    let done = u128::from(written.get().min(total.get())) * 1000 / u128::from(total.get());
    Done::try_new(u16::try_from(done).unwrap_or(1000)).unwrap_or(Done::bounded(1000))
}

/// Notes that job `job` got `done` of its work, in `phase`.
fn progress(session: &Session, job: JobId, done: Permille<u16>, phase: &str) {
    session.work.jobs().progress(job, done, phase);
    session.note(ChangeKind::Jobs);
}

/// Ends job `job` as `ended`.
fn end(session: &Session, job: JobId, ended: Ended<'_>) {
    session.work.jobs().end(job, ended);
    session.note(ChangeKind::Jobs);
}

/// A file's run until it joins its tape: dropped before, it is dropped from the store, and one the store cannot drop
/// is logged.
struct Unjoined(Option<FileRun>);

impl Drop for Unjoined {
    fn drop(&mut self) {
        if let Some(run) = self.0.take()
            && let Err(left) = run.abort()
        {
            marks::sound_failed(NOT_OPENED, &left);
        }
    }
}
