//! A sound file read into the session as a job (FILE-2): its run is begun at once, its samples written by a task
//! outside the tapes' lock, and the run joins its tape once the file is read.
//!
//! A file placed onto a track it widens (FILE-10) has the job write each run the track shows anew, as the wider type,
//! and put the copies in the places of those runs together with the new run, under one lock of the tapes: the lane
//! never shows a run of another type. Each analysis lane computes its part over a copy anew.
//!
//! A session asked to spill first moves its data to disk before the samples go in, so RAM holds only the store's
//! pieces in flight. `session.jobs.cancel` stops the read between blocks; a read cancelled or failed drops its run.
//!
//! A damaged file gives its good part: the phase the job ends in says what is missing.

use crate::marks;
use crate::sound::{Found, NOT_OPENED, Start};
use crate::state::Session;
use core::ops::ControlFlow;
use std::sync::Arc;
use sw_api_types::eventfull_core::TypedItemOwned;
use sw_api_types::{ActorId, LimitError, RunId, SessionTime, TAPE_NAME_MAX, TrackId};
use sw_capture::{Tick, TickSpan};
use sw_items::tape::FILE_NAME_MAX;
use sw_jobs::{Ended, Stop};
use sw_session::{FileRun, Joins, TapeError};
use sw_session_api::{ChangeKind, JOBS_MAX, JobId, READ_BUT, SessionError};
use sw_session_host::calls::{connection, tape_error};
use sw_sound::{SoundError, Stored, TrackSound};
use sw_sound_files::SoundFile;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::prefix::Milli;
use ww_si::units::Ratio;
use ww_si::units::Sample;
use ww_si::{Count, Fixed, Range};

/// The name of a read's task.
pub const TASK: &str = "sw-sound-read";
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
    /// Where its first sample goes, and what dates its run there.
    pub(crate) start: Start,
    /// How its track stores a sample: as the file does, or as the track it is a layer of holds both (FILE-4, FILE-10).
    pub(crate) stored: Stored,
    /// The runs of the track it is a layer of, oldest first, to write anew as `stored` (FILE-10).
    pub(crate) rewrites: Vec<Rewrite>,
    /// Whether the session spills to disk before the samples go in.
    pub(crate) spill_first: bool,
    /// The command that asked for it, the job's path.
    pub(crate) command: &'static str,
}

/// A run of the track a file is placed onto, to write anew as the track's wider type (FILE-10).
pub(crate) struct Rewrite {
    /// The run.
    pub(crate) run: RunId,
    /// Its sound, as the store holds it.
    pub(crate) sound: TrackSound,
    /// Where its first sample stands.
    pub(crate) start: SessionTime,
    /// What its file said of itself, which the copy's record keeps.
    pub(crate) source: Option<TypedItemOwned>,
    /// Whether it shows over its own span alone, a layer over the runs before it, rather than over its whole track.
    pub(crate) layer: bool,
}

/// Begins the run of `plan`'s file in `session` and starts the job that reads it.
///
/// # Errors
///
/// [SessionError::Limit] when every job of the session runs; the tapes' errors when there is no room for the run.
pub(crate) fn start(session: &Arc<Session>, cx: &CallContext, plan: Plan) -> Reply<(JobId, RunId)> {
    let me = session.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let source = sw_sound::source_item(&sw_sound::source(&plan.found.sound)).map_err(|e| Error::internal(e.to_string()))?;
    let mut run = session.tapes().begin_file(&plan.joins, Some(source), plan.start.at).map_err(tape_error)?;
    run.name(plan.file.clone());
    if let Some(dated) = plan.start.dated {
        run.dated(dated);
    }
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
    progress(session, job, Done::bounded(0), READING);
    true
}

/// Runs the job of `actor`: writes the file's samples on `run` and the copies of the runs it widens, puts the copies in
/// their places and adds the run to its tape, and computes the analyses of the lanes it lies on (TL-244).
fn read(session: &Arc<Session>, (plan, actor): (Plan, ActorId), mut run: Unjoined, (job, stop): (JobId, &Stop)) {
    let Plan { found, name, joins, stored, rewrites, .. } = plan;
    let Found { mut sound, .. } = found;
    let file_samples = sw_sound::samples(&sound);
    let total = file_samples.map(|file| rewrites.iter().fold(file, |sum, rewrite| sum + rewrite.sound.samples()));
    let mut progress = Progress { session, job, stop, total, before: Count::new(0), told: None };
    let capture = run.0.as_mut().expect("held until it joins its tape").capture();
    // The file's first sample is tick 0 of the run's own clock, which stands at the plan's start.
    let written = sw_sound::write_paced(capture, &mut sound, (&name, Tick(0), stored), &mut |n| progress.pace(n));
    let opened = match written {
        Ok(opened) => opened,
        Err(error) => return Halt::Sound(error).end(session, job),
    };
    progress.passed(file_samples.unwrap_or(Count::new(0)));
    let copies = match copies(session, (&rewrites, &joins), (&name, stored), &mut progress) {
        Ok(copies) => copies,
        Err(halt) => return halt.end(session, job),
    };
    let placed = session.change_tapes(|tapes| {
        let copies = copies
            .into_iter()
            .map(|(old, mut copy, span)| (old, copy.0.take().expect("held until it joins its tape"), span));
        tapes.replace_file_runs(copies.collect())?;
        tapes.add_file(run.0.take().expect("held until it joins its tape"), joins, opened.span)
    });
    match placed {
        Ok(_) => {
            sw_jobs::fill(session, actor);
            tell_missing(session, job, &sound);
            end(session, job, Ended::Done);
        }
        Err(error) => Halt::Tape(error).end(session, job),
    }
}

/// Writes each run of `rewrites` anew as `stored`, on a run that joins `joins` under the track's name `name`: the
/// copies, oldest first, each with the run it replaces and the span it was written over on its own clock (FILE-10).
fn copies(
    session: &Session,
    (rewrites, joins): (&[Rewrite], &Joins),
    (name, stored): (&str, Stored),
    progress: &mut Progress<'_>,
) -> Result<Vec<(RunId, Unjoined, TickSpan)>, Halt> {
    let mut copies = Vec::with_capacity(rewrites.len());
    for rewrite in rewrites {
        let begun = session.tapes().begin_copy(rewrite.run, joins, rewrite.source.clone(), rewrite.start);
        let mut run = begun.map_err(Halt::Tape)?;
        if rewrite.layer {
            run.layer_of(rewrite.sound.track());
        }
        let mut copy = Unjoined(Some(run));
        let capture = copy.0.as_mut().expect("held until it joins its tape").capture();
        let span = sw_sound::rewrite(capture, &rewrite.sound, (name, stored), &mut |n| progress.pace(n)).map_err(Halt::Sound)?;
        progress.passed(rewrite.sound.samples());
        copies.push((rewrite.run, copy, span));
    }
    Ok(copies)
}

/// How far a job's writes got, which it tells as its progress.
struct Progress<'a> {
    session: &'a Session,
    job: JobId,
    stop: &'a Stop,
    /// The samples of every write, each with every channel; none where the file does not say its length.
    total: Option<Count<Sample, u64>>,
    /// The samples of the writes done.
    before: Count<Sample, u64>,
    /// The progress told last.
    told: Option<Done>,
}

impl Progress<'_> {
    /// Tells that the write under way got `written` samples, unless the job was cancelled: then it breaks.
    fn pace(&mut self, written: Count<Sample, u64>) -> ControlFlow<()> {
        if self.stop.asked() {
            return ControlFlow::Break(());
        }
        let done = permille(self.before + written, self.total);
        if self.told != Some(done) {
            self.told = Some(done);
            progress(self.session, self.job, done, READING);
        }
        ControlFlow::Continue(())
    }

    /// Notes that a write of `samples` is done.
    fn passed(&mut self, samples: Count<Sample, u64>) {
        self.before = self.before + samples;
    }
}

/// Why a job stopped before its end.
enum Halt {
    /// A write failed or was stopped.
    Sound(SoundError),
    /// A run was not begun.
    Tape(TapeError),
}

impl Halt {
    /// Ends job `job` of `session`: cancelled where it was stopped, else failed.
    fn end(self, session: &Session, job: JobId) {
        let error: &dyn core::error::Error = match &self {
            Self::Sound(SoundError::Stopped) => return end(session, job, Ended::Cancelled),
            Self::Sound(error) => error,
            Self::Tape(error) => error,
        };
        marks::sound_failed(NOT_OPENED, error);
        end(session, job, Ended::Failed(&error.to_string()));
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
fn progress(session: &Session, job: JobId, done: Done, phase: &str) {
    session.work.jobs().progress(job, done.unbounded(), phase);
    session.note(ChangeKind::Jobs);
}

/// Says in the phase of `job` what of `sound`, read to its end, is missing; nothing for a whole file.
fn tell_missing(session: &Session, job: JobId, sound: &SoundFile) {
    if let Some(missing) = sound.missing() {
        marks::sound_incomplete(&missing);
        progress(session, job, Done::bounded(1000), &format!("{READ_BUT}{missing}"));
    }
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
