//! A decoder or an analysis that is a program of its own (DEC-7): a job starts it over one track, and the tracks it makes
//! are the result.
//!
//! A part of a program's lane keeps one entry in the session's list (`crate::analysis::whole`). Each run of the program
//! writes a run of its own that nothing shows, and only one the program finished takes the place of the result before. So
//! a program that crashes, does not answer, or sends more than the session has room for leaves what was there, and its job
//! says why.
//!
//! The program gets the track it is started on and nothing else. A track still recorded is read once its recording
//! ends. A program with the network is started by a direct [start] alone, which the session's gate judges as a call that sends
//! data out: a lane brought up to its runs, a new span and a stale result computed again refuse it with the reason.

mod menu;
mod record;
mod room;

pub use menu::{COMPUTE, REMOVE, chosen, entry_id_of, input_of};
pub(crate) use menu::{analyse_entries, is_entry, settings_entries};
pub(crate) use record::without_version;

use crate::analysis::whole::{self, Came, Live, New};
use crate::analysis::{self, Done, Found, Kind, On, Window, lane, several, span};
use crate::jobs::{Ended, Stop};
use crate::program::{MadeBy, ProgramJob, ProgramSource, Programmed};
use crate::work::{Host, Reply, bounded, settings_refused};
use eventfull_core::ClockSpan;
use record::SettingsOwned;
use room::Room;
use std::sync::Arc;
use sw_analyses_api::{ProgrammedInfoOwned, ProgrammedSettingsOwned, ResultLane};
use sw_api_types::{ActorId, LimitError, RunId, TimeRange, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, TickSpan};
use sw_producers::recorded;
use sw_session_api::{ChangeKind, JobId, SessionError};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos, Permille};

/// The producer a program's runs name.
const PRODUCER: &str = "sw_program";
/// The phase of a job whose input is still recorded.
const WAITING: &str = "waiting for the recording to end";
/// How long a job waits at least between two looks at an input still recorded.
const LOOK_AGAIN: Nanos<i64> = Nanos::new(1_000_000_000);
/// Most bytes of a program's error in the app's own log: a mark holds 128 of arguments.
const LOGGED_MAX: usize = 96;
/// Why a program with the network is not started by itself.
const BY_HAND: &str = "it can send the lane's data out: start it yourself on the lane";
/// Why the program settings name does not run.
const NOT_HERE: &str = "no program allowed on this PC has this decoder or analysis";

/// The results of programs.
pub(crate) static KIND: Kind<Programmed> = Kind {
    path: "session.analyses.start",
    phase: "starting the program",
    task: "program",
    producer: PRODUCER,
    max: sw_analyses_api::PROGRAMMED_MAX,
    results: |work| &work.programmed,
    found,
    save: |settings| settings.script.save,
    added: |settings| settings.script.added,
    reads,
    live: false,
};

/// Whether run and track of `track` are in `store`: which programs read it is asked of each ([takes](crate::program::RunProgram::takes)).
fn reads(store: &Store, track: TrackRef) -> bool {
    store.described(track.run).is_ok_and(|described| described.track_by_id(track.track).is_some())
}

/// The result run `run` of `captures` holds; `None` for a run of another producer.
fn found(captures: &Captures, run: RunId) -> Option<Found<Programmed>> {
    let (input, settings) = recorded::input_of::<SettingsOwned>(captures.store(), run, PRODUCER)?;
    let tracks = record::tracks_of(captures.store(), run)?;
    several::found(captures, (input, settings.span), of_record(settings)?, tracks)
}

/// The lane and the part a run's record names; `None` for settings longer than a command takes.
fn of_record(record: SettingsOwned) -> Option<(ResultLane, Programmed)> {
    let settings = ProgrammedSettingsOwned {
        program: MaxLen::new(record.program).ok()?,
        pipeline: MaxLen::new(record.pipeline).ok()?,
        settings: MaxLen::new(record.settings).ok()?,
    };
    let made = (!record.version.is_empty()).then(|| MadeBy { version: record.version, settings: settings.clone() });
    Some((record.lane, Programmed { made, ..Programmed::new(settings) }))
}

/// The session's results of programs.
pub fn list<H: Host>(session: &H) -> Vec<ProgrammedInfoOwned> {
    analysis::list(&KIND, session, |entry| ProgrammedInfoOwned {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings.settings.clone(),
        version: bounded(entry.settings.version()),
        job: entry.job,
        written: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
        more: MaxLen::new(entry.settings.more.clone()).expect("tracks_of gives at most PROGRAM_TRACKS_MAX tracks"),
    })
}

/// Runs the program `settings` names over lane `lane` of `input`'s track as jobs of `actor`, a part per run on it: the
/// parts it lacks with its own settings, else every part anew. No lane: a new one beside those the track has, over `span`
/// alone where one is given. The job of `input`'s part.
///
/// A program with the network runs only where the call `may_send` the track's data out: who calls had it judged so.
///
/// # Errors
///
/// An invalid argument for a program that is not allowed on this PC, a track it does not read, and settings it does not
/// have, each with the reason; the limits of results and jobs.
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    (settings, may_send): (ProgrammedSettingsOwned, bool),
) -> Reply<JobId> {
    let part: lane::Part<H, Programmed> = if may_send { part } else { part_later };
    lane::start(&KIND, session, (input, (lane, span), Programmed::new(settings)), part)
}

/// Drops lane `lane` over `input`'s track with every track of it, and stops its jobs.
///
/// # Errors
///
/// [SessionError::NotFound] for a lane that is not there.
pub fn drop_lane<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Makes again the part over `input` that a project's recipe names, with `settings` in shrink_wrap bytes.
///
/// # Errors
///
/// [settings_refused] for settings this version cannot read; what the begin of the part answers.
pub(crate) fn again<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, settings: &[u8]) -> Reply<JobId> {
    let read = |settings: &SettingsOwned| settings.span;
    let on = span::of_recipe_settings(&**session.0, (input.run, settings), (read, of_record))?;
    part_later(session, input, on)
}

/// Brings the programs' lanes up to the runs on them: call it when a run or a job ended.
pub(crate) fn fill<H: Host>((session, actor): (&Arc<H>, ActorId)) {
    for (input, on) in lane::lacking(&KIND, &**session) {
        let lane = on.0;
        if whole::is_running(&KIND, &**session, (input, lane)) {
            continue;
        }
        if let Err(error) = part_later((session, actor), input, on) {
            lane::refused(&KIND, (session, actor), (input, &[lane]), &error);
        }
    }
}

/// [begin] for a start of its own, which was judged as one that may send data out.
fn part<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, on: On<Programmed>) -> Reply<JobId> {
    let source = source_of(&**session.0, &on.2.settings)?;
    begin(session, input, (on, source))
}

/// [begin] for a part that follows from something else: another run, a new span, a project's recipe. Nobody judged
/// whether the lane's data may leave this PC, so a program with the network is refused.
pub(crate) fn part_later<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, on: On<Programmed>) -> Reply<JobId> {
    let source = source_of(&**session.0, &on.2.settings)?;
    if source.has_network {
        return Err(settings_refused(BY_HAND));
    }
    begin(session, input, (on, source))
}

/// The program `settings` name, among those allowed on this PC.
fn source_of<H: Host>(session: &H, settings: &ProgrammedSettingsOwned) -> Reply<ProgramSource> {
    let named = |source: &ProgramSource| source.program == settings.program.as_str() && source.pipeline == settings.pipeline.as_str();
    session.programs().into_iter().find(named).ok_or_else(|| settings_refused(NOT_HERE))
}

/// Runs the program `source` over `input`'s run alone, a part of the lane of `on`, in place of the result before.
fn begin<H: Host>(
    (session, actor): (&Arc<H>, ActorId),
    input: TrackRef,
    ((lane, span, on), source): (On<Programmed>, ProgramSource),
) -> Reply<JobId> {
    let captures = session.tapes().captures().clone();
    source.run.takes(captures.store(), input).map_err(|why| settings_refused(&why))?;
    source.run.check(on.settings.settings.as_str()).map_err(|why| settings_refused(&why))?;
    let window = span::window(&**session, &captures, input, span).ok_or_else(span::uncovered)?;
    let Ok((job, stop)) = session.work().jobs().start(KIND.path, actor, KIND.phase) else {
        return Err(CallError::Api(SessionError::Limit {
            limit: LimitError::TooMany { max: sw_session_api::JOBS_MAX as u32 },
        }));
    };
    let settings = on.settings;
    let task = Task { input, lane, settings, source, window, job, stop };
    let output = match list_part(session, &captures, (&task, span)) {
        Ok(output) => output,
        Err(error) => {
            session.work().jobs().end(job, Ended::Cancelled);
            return Err(error);
        }
    };
    spawn((session, actor), captures, task, output);
    Ok(job)
}

/// Gives the job of `task` its part of the lane, over `span`: the run it shows. A part that is there keeps what it
/// shows, and a new one shows an empty track.
fn list_part<H: Host>(session: &Arc<H>, captures: &Captures, (task, span): (&Task, Option<TimeRange>)) -> Reply<RunId> {
    let at = (task.input, task.lane);
    let change = |part: &mut Programmed| part.settings = task.settings.clone();
    if let Some(shown) = whole::take_over(&KIND, &**session, (at, span), (task.job, Some(task.stop.clone())), change) {
        return Ok(shown.run);
    }
    let options = whole::options(&KIND, (&**session, captures), (task.input, true));
    let settings = task.record("");
    let on = (task.input, task.window.range);
    let output = record::empty(captures, on, (&settings, &task.source.label), options);
    let output = output.map_err(|error| Error::internal(error.to_string()))?;
    let shown = record::show(captures.store(), &[output], &[task.window.range]);
    let shown = shown.map_err(|error| Error::internal(error.to_string()).into());
    let new = New {
        at,
        span,
        settings: Programmed::new(task.settings.clone()),
        output,
    };
    let listed = shown.and_then(|()| whole::add(&KIND, &**session, new, (task.job, Some(task.stop.clone()))));
    if let Err(error) = listed {
        whole::drop_run(&**session, captures, output.run);
        return Err(error);
    }
    Ok(output.run)
}

/// One job: a program over one run.
struct Task {
    input: TrackRef,
    lane: ResultLane,
    settings: ProgrammedSettingsOwned,
    source: ProgramSource,
    window: Window,
    job: JobId,
    stop: Stop,
}

impl Task {
    /// What the record of a run made by `version` of the program keeps; an empty version for the run of a new lane.
    fn record(&self, version: &str) -> SettingsOwned {
        SettingsOwned {
            program: self.settings.program.as_str().to_owned(),
            pipeline: self.settings.pipeline.as_str().to_owned(),
            version: version.to_owned(),
            settings: self.settings.settings.as_str().to_owned(),
            lane: self.lane,
            span: self.window.read,
        }
    }

    /// The version of the program as a result says it, never empty.
    fn version(&self) -> String {
        let version: MaxLen<String, { sw_analyses_api::PROGRAM_VERSION_MAX }> = bounded(&self.source.version);
        if version.as_str().is_empty() {
            "unknown".to_owned()
        } else {
            version.as_str().to_owned()
        }
    }

    /// Where the result shows: over what an input read whole covers, else over the span that was read.
    fn ranges(&self, captures: &Captures) -> Vec<Option<ClockSpan>> {
        if self.window.read.is_none() {
            let covered = whole::covered(captures, self.input);
            if !covered.is_empty() {
                return covered.into_iter().map(Some).collect();
            }
        }
        vec![self.window.range]
    }
}

/// Starts the task that runs `task` of `actor`, whose part shows `output`; a task that cannot start fails the job.
fn spawn<H: Host>((session, actor): (&Arc<H>, ActorId), captures: Captures, task: Task, output: RunId) {
    let (id, host, held) = (task.job, Arc::clone(session), captures.clone());
    let work = async move { run((&host, actor), &captures, (task, output)).await };
    let refused = || finish((&**session, &held), (id, output), Err("no task started".to_owned()));
    analysis::spawn(&KIND, (session, actor), work, refused);
}

/// Runs `task` of `actor`, whose part shows `output`, to its end and says how it ended.
async fn run<H: Host>(session: (&Arc<H>, ActorId), captures: &Captures, (task, mut output): (Task, RunId)) {
    let ended = if ended_input(&**session.0, captures, &task).await {
        make(session, captures, (&task, &mut output)).await
    } else {
        Ok(false)
    };
    if let Err(why) = &ended {
        logweaver_marks::warn!(
            name: "program.failed",
            "a program over a track failed: {why}",
            why: str = bounded::<LOGGED_MAX>(why).as_str()
        );
    }
    finish((&**session.0, captures), (task.job, output), ended);
}

/// Waits until what `task` reads is all there: `false` once the job is asked to stop.
async fn ended_input<H: Host>(session: &H, captures: &Captures, task: &Task) -> bool {
    let mut live = Live::of(captures, task.input, task.window.read.map(TickSpan::end));
    let mut told = false;
    while !task.stop.asked() {
        if !live.grows(session, captures) {
            return true;
        }
        if !told {
            told = true;
            session.work().jobs().progress(task.job, Permille::new(0), WAITING);
            session.note(ChangeKind::Jobs);
        }
        live.more(captures, &task.stop, session.pause(LOOK_AGAIN)).await;
    }
    false
}

/// Runs the program of `task` and shows what it made in place of `output`: `false` once the job is asked to stop, or its
/// part is another job's by now. Every run it began and that does not show is dropped.
async fn make<H: Host>(
    (session, actor): (&Arc<H>, ActorId),
    captures: &Captures,
    (task, output): (&Task, &mut RunId),
) -> Result<bool, String> {
    let room = Arc::new(Room::of(Arc::clone(session)));
    let version = task.version();
    let job = program_job((session, actor), captures, (task, &version), &room);
    let ended = task.source.run.run(job).await;
    let shown = match &ended {
        Ok(Some(run)) => show((&**session, captures), (task, &version), *run, &room),
        Ok(None) => Ok(false),
        // what the session has no room for tells more than the end it brought
        Err(why) => Err(room.full().unwrap_or_else(|| why.clone())),
    };
    let kept = ended.ok().flatten().filter(|_| matches!(shown, Ok(true)));
    if let Some(run) = kept {
        *output = run;
    }
    room.end(captures, kept);
    shown
}

/// What the program of `task` gets, its runs begun in `room` and made by `version`.
fn program_job<H: Host>(
    (session, actor): (&Arc<H>, ActorId),
    captures: &Captures,
    (task, version): (&Task, &str),
    room: &Arc<Room<H>>,
) -> ProgramJob {
    let settings = task.record(version);
    let (input, range) = (task.input, task.window.range);
    let begin = {
        let (host, captures, room) = (Arc::clone(session), captures.clone(), Arc::clone(room));
        Arc::new(move || {
            let options = whole::options(&KIND, (&*host, &captures), (input, true));
            record::begin(&captures, (input, range), &settings, options).inspect(|writer| room.begun(writer.id()))
        })
    };
    let tell = {
        let (host, job) = (Arc::clone(session), task.job);
        Arc::new(move |done: Option<Permille<u16>>, phase: &str| {
            // at most all of it, whatever the program says
            let done = done.and_then(|done| Done::try_new(done.get()).ok()).unwrap_or(Done::bounded(0));
            host.work().jobs().progress(job, done.unbounded(), phase);
            host.note(ChangeKind::Jobs);
        })
    };
    let room = Arc::clone(room);
    ProgramJob {
        captures: captures.clone(),
        input,
        read: task.window.read,
        settings: task.settings.settings.as_str().to_owned(),
        lane: task.lane,
        producer: PRODUCER,
        begin,
        has_room: Arc::new(move |bytes| room.take(bytes)),
        by_person: !session.is_counted(actor),
        stop: task.stop.clone(),
        tell,
    }
}

/// Shows run `run`, made whole by `version` for `task`, in place of what its part shows: whether the part is still the
/// job's.
fn show<H: Host>((session, captures): (&H, &Captures), (task, version): (&Task, &str), run: RunId, room: &Room<H>) -> Result<bool, String> {
    let (tracks, written) = record::tracks_of(captures.store(), run).ok_or("the program made no track, or its result does not read")?;
    let Some((first, more)) = tracks.split_first() else {
        return Ok(false);
    };
    record::show(captures.store(), &tracks, &task.ranges(captures)).map_err(|error| format!("the result does not show: {error}"))?;
    room.keep(captures, run);
    Ok(whole::swap(&KIND, (session, captures), task.job, (*first, written), |part| {
        part.made = Some(MadeBy { version: version.to_owned(), settings: task.settings.clone() });
        more.clone_into(&mut part.more);
    }))
}

/// Ends job `job`, whose part shows `output`: `true` with all its work done, `false` once it was asked to stop, or why
/// it failed.
fn finish<H: Host>((session, captures): (&H, &Captures), (job, output): (JobId, RunId), ended: Result<bool, String>) {
    let (came, how) = match &ended {
        Ok(true) => (Came::Done, Ended::Done),
        Ok(false) => (Came::Stopped, Ended::Cancelled),
        Err(why) => (Came::Failed, Ended::Failed(why)),
    };
    whole::end(
        &KIND,
        (session, captures),
        (job, output, came),
        (|part: &Programmed| part.made.is_none(), |_: &mut Programmed| {}),
    );
    session.work().jobs().end(job, how);
    session.note(ChangeKind::Jobs);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(version: &str) -> SettingsOwned {
        SettingsOwned {
            program: "tool".to_owned(),
            pipeline: "edges".to_owned(),
            version: version.to_owned(),
            settings: String::new(),
            lane: ResultLane(2),
            span: None,
        }
    }

    #[test]
    fn a_record_with_no_version_holds_nothing_made() {
        let (lane, part) = of_record(record("")).expect("short settings");
        assert_eq!((lane, part.version()), (ResultLane(2), ""), "an empty lane");
        assert!(part.made.is_none(), "nothing was made");
        let (_, part) = of_record(record("1.2.0")).expect("short settings");
        assert_eq!(part.version(), "1.2.0", "a result of that version");
    }

    #[test]
    fn a_result_of_other_settings_says_no_version() {
        let (_, part) = of_record(record("1.2.0")).expect("short settings");
        let settings = MaxLen::new("{\"edges\":{\"level\":1}}".to_owned()).expect("short");
        let changed = Programmed {
            settings: ProgrammedSettingsOwned { settings, ..part.settings.clone() },
            ..part.clone()
        };
        assert_eq!(changed.version(), "", "it was not made with these settings");
        assert!(changed != part, "another lane's settings");
    }
}
