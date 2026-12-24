//! An analysis written as a script (SCR-4): a job calls its `analyse(input, settings)` over a series, and the tracks it
//! makes are the result.
//!
//! A part of a script's lane keeps one entry in the session's list ([crate::analysis::whole]). Each call of the script
//! writes a finished run, and that run takes the place of the one before. So an error, a stop or a new text leaves what
//! was there, and the lane says that it is of an older text ([ScriptedInfoOwned::revision]).
//!
//! A script is run again when its input grows, its settings change or its text changes. A text that failed over an input
//! that ended is not run again before it changes ([Scripted::tried]); while the input grows, its lane tells the error
//! and the next samples run it again ([tries]). A new text ends the job that runs the one before; removing the script
//! ends its jobs, and what they made stays. A script that waits for its first Run is never started, whoever asks:
//! its lane has a job that failed with the reason ([wait]). The first Run calls [text_changed].

mod menu;
mod samples;
mod tries;
mod write;

pub use menu::{COMPUTE, REMOVE, chosen};
pub(crate) use menu::{analyse_entries, settings_entries};

use crate::analysis::whole::{self, Came, Live, New};
use crate::analysis::{self, Found, Kind, On, Window, lane, span};
use crate::jobs::{Ended, Stop};
use crate::why::failing;
use crate::work::{Host, Reply, bounded, settings_refused};
use samples::StoreSamples;
use std::sync::Arc;
use sw_api_types::{ActorId, LimitError, RunId, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, TickSpan};
use sw_producers::recorded;
use sw_producers::series::Series;
use sw_script::{Go, Language, Limits, MadeData, MadeTrack, Samples, Value};
use sw_script_api::{ScriptId, ScriptRevision};
use sw_session_api::{ChangeKind, JobId, ResultLane, ScriptedInfoOwned, ScriptedSettingsOwned, SessionError};
use tries::Tries;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The producer a script's runs name.
const PRODUCER: &str = "sw_script";
/// The phase of a job that ran the script over all of a run still recorded and waits for more of it.
const FOLLOWING: &str = "following live";
/// Most steps of one call of `analyse`.
const STEPS_MAX: u64 = 2_000_000_000;
/// Most bytes of a script's error in the app's own log: a mark holds 128 of arguments.
const LOGGED_MAX: usize = 96;
/// What a lane says while its script waits.
const WAITS: &str = "waits for a first Run: the script came with the project, and no one here wrote or ran it";

/// The text of a script and what runs it.
#[derive(Clone)]
pub struct Source {
    /// Its name.
    pub name: String,
    /// Its text.
    pub text: String,
    /// Its text's revision.
    pub revision: ScriptRevision,
    /// Whether it waits for a first Run: nothing of it is run until then.
    pub waits: bool,
    /// The language it is written in.
    pub language: Arc<dyn Language>,
}

/// Why a session gives no [Source] of a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoScript {
    /// The project has no such script, or it is no analysis.
    Unknown,
    /// This app runs no scripts, for the reason given.
    NoLanguage(&'static str),
}

/// What a computed result was made with.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MadeWith {
    revision: ScriptRevision,
    settings: ScriptedSettingsOwned,
}

/// The settings of a part, and what its script came to.
///
/// Two are equal when their settings are: that is what makes two parts of one lane.
#[derive(Debug, Clone)]
pub(crate) struct Scripted {
    /// The settings its lane has now.
    settings: ScriptedSettingsOwned,
    /// What the tracks it shows were made with; `None` before the first are.
    made: Option<MadeWith>,
    /// The tracks after the first.
    more: Vec<TrackRef>,
    /// The revision its script was last started with, by a person or by itself; 0 for none.
    tried: ScriptRevision,
    /// The revision its lane last said that it waits; 0 for none.
    told: ScriptRevision,
}

impl PartialEq for Scripted {
    fn eq(&self, other: &Self) -> bool {
        self.settings == other.settings
    }
}

impl Scripted {
    /// A part of a lane with `settings`, nothing made yet.
    fn new(settings: ScriptedSettingsOwned) -> Self {
        let none = ScriptRevision(0);
        Self { settings, made: None, more: Vec::new(), tried: none, told: none }
    }

    /// The revision of what it shows; 0, which no text has, where it shows nothing or the result of other settings.
    fn revision(&self) -> ScriptRevision {
        let made = self.made.as_ref().filter(|made| made.settings == self.settings);
        made.map_or(ScriptRevision(0), |made| made.revision)
    }

    /// Whether the text of `revision` gives another result than the one it shows, and was not tried; for a text that
    /// `waits`, whether its lane has not said so yet.
    fn is_behind(&self, (revision, waits): (ScriptRevision, bool)) -> bool {
        let last = if waits { self.told } else { self.tried };
        self.revision() != revision && last != revision
    }

    /// Notes that the text of `revision` was begun, or that its lane said that it `waits`: not again before it changes.
    fn begun(&mut self, (revision, waits): (ScriptRevision, bool)) {
        *(if waits { &mut self.told } else { &mut self.tried }) = revision;
    }
}

/// The results of analysis scripts.
pub(crate) static KIND: Kind<Scripted> = Kind {
    path: "session.analyses.start",
    phase: "running the script",
    task: "script-analysis",
    producer: PRODUCER,
    max: sw_session_api::SCRIPTED_MAX,
    results: |work| &work.scripted,
    found,
    save: |settings| settings.script.save,
    added: |settings| settings.script.added,
    reads,
    live: true,
};

/// Whether a script reads `track` of `store`: a series of one real number a sample, whose samples the project holds.
fn reads(store: &Store, track: TrackRef) -> bool {
    let series = Series::of_numbers(store, (track.run, track.track));
    series.is_some_and(|series| series.is_real() && series.channels.get() == 1)
}

/// The result run `run` of `captures` holds; `None` for a run of another producer.
fn found(captures: &Captures, run: RunId) -> Option<Found<Scripted>> {
    let (input, settings) = recorded::input_of::<write::SettingsOwned>(captures.store(), run, PRODUCER)?;
    let (tracks, written) = write::tracks_of(captures.store(), run)?;
    let (first, more) = tracks.split_first()?;
    let read = settings.span;
    let (lane, mut found) = of_record(settings)?;
    more.clone_into(&mut found.more);
    Found::of((input, read), (lane, found), (first.track, written), captures)
}

/// The lane and the part a run's record names; `None` for settings longer than a command takes.
fn of_record(record: write::SettingsOwned) -> Option<(ResultLane, Scripted)> {
    let settings = ScriptedSettingsOwned {
        script: record.script,
        settings: MaxLen::new(record.settings).ok()?,
    };
    let made = (record.revision != ScriptRevision(0)).then(|| MadeWith { revision: record.revision, settings: settings.clone() });
    let part = Scripted { made, tried: record.revision, ..Scripted::new(settings) };
    Some((record.lane, part))
}

/// The session's results of analysis scripts.
pub fn list<H: Host>(session: &H) -> Vec<ScriptedInfoOwned> {
    analysis::list(&KIND, session, |entry| ScriptedInfoOwned {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings.settings.clone(),
        revision: entry.settings.revision(),
        job: entry.job,
        written: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
        more: MaxLen::new(entry.settings.more.clone()).expect("write gives a run at most SCRIPT_TRACKS_MAX tracks"),
    })
}

/// Runs the script `settings` names over lane `lane` of `input`'s track as jobs of `actor`, a part per run on it: the
/// parts it lacks with its own settings, else every part anew. No lane: a new one beside those the track has, over `span`
/// alone where one is given. The job of `input`'s part. A script that waits for its first Run is not started: the job
/// failed with that reason.
///
/// # Errors
///
/// [SessionError::NotSeries] for a track a script does not read; an invalid argument for a script the project lacks, a
/// text whose `settings` fail, and a setting it does not have or of another kind, by its name; the limits of results
/// and jobs.
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: ScriptedSettingsOwned,
) -> Reply<JobId> {
    lane::start(&KIND, session, (input, (lane, span), Scripted::new(settings)), part)
}

/// Drops lane `lane` over `input`'s track with every track of it, and stops its jobs.
///
/// # Errors
///
/// [SessionError::NotFound] for a lane that is not there.
pub fn drop_lane<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Lets the lane one of whose tracks is `output` cover `span` from now on; `None` where no script made that track.
pub(crate) fn respan<H: Host>(session: (&Arc<H>, ActorId), (output, span): (TrackId, Option<TimeRange>)) -> Option<Reply<JobId>> {
    let first = first(&**session.0, output)?;
    lane::respan(&KIND, session, (first.track, span), part)
}

/// The first track of the result that made track `output`, which names it; `None` where no script made that track.
fn first<H: Host>(session: &H, output: TrackId) -> Option<TrackRef> {
    let of = |entry: &analysis::Entry<Scripted>| {
        let ours = entry.output.track == output || entry.settings.more.iter().any(|track| track.track == output);
        ours.then_some(entry.output)
    };
    analysis::list(&KIND, session, of).into_iter().flatten().next()
}

/// The track that names the result `output` is of: its first where a script made it, else `output`.
pub(crate) fn first_of<H: Host>(session: &H, output: TrackRef) -> TrackRef {
    first(session, output.track).unwrap_or(output)
}

/// Makes again the part over `input` that a project's recipe names, with `settings` in shrink_wrap bytes.
///
/// # Errors
///
/// [settings_refused] for settings this version cannot read; what the begin of the part answers.
pub(crate) fn again<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, settings: &[u8]) -> Reply<JobId> {
    let read = |settings: &write::SettingsOwned| settings.span;
    let on = span::of_recipe_settings(&**session.0, (input.run, settings), (read, of_record))?;
    part_later(session, input, on)
}

/// Brings the scripts' lanes up to the runs on them and to their texts: call it when a run or a job ended. A run whose
/// part failed or was stopped has one, so it is not begun again; the other runs get theirs.
pub(crate) fn fill<H: Host>((session, actor): (&Arc<H>, ActorId)) {
    for (input, on) in lane::lacking(&KIND, &**session) {
        let at = (input, on.0);
        if session.script(on.2.settings.script).is_err() || whole::is_running(&KIND, &**session, at) {
            continue;
        }
        if let Err(error) = part_later((session, actor), input, on) {
            lane::refused(&KIND, (session, actor), (input, &[at.1]), &error);
        }
    }
    rerun((session, actor), |_| true);
}

/// Runs the parts of script `script` again, as its text changed or got its first Run, or ends them, as it was removed;
/// `actor` is who did that. A part whose job another one started counts as theirs.
pub fn text_changed<H: Host>(session: &Arc<H>, actor: ActorId, script: ScriptId) {
    rerun((session, actor), |of| of == script);
}

/// Runs each part again whose script, one `ours` names, has a text it was not tried with; a job that still runs the text
/// before ends. The parts of a script that is gone end.
fn rerun<H: Host>((session, actor): (&Arc<H>, ActorId), ours: impl Fn(ScriptId) -> bool) {
    // no list is locked while the scripts are read
    let all = whole::due(&KIND, &**session, |part| ours(part.settings.script));
    for (at, span, settings, job) in all {
        let Ok(source) = session.script(settings.settings.script) else {
            whole::ask_to_stop(&KIND, &**session, at);
            continue;
        };
        if !settings.is_behind((source.revision, source.waits)) {
            continue;
        }
        let added_by = job.and_then(|job| session.work().jobs().get(job).map(|job| job.actor)).unwrap_or(actor);
        match part_later((session, added_by), at.0, (at.1, span, settings)) {
            Ok(_) => {}
            // all jobs run: the end of the next one comes here again
            Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { .. } })) => return,
            Err(error) => {
                whole::change(&KIND, &**session, at, |part| part.begun((source.revision, source.waits)));
                lane::refused(&KIND, (session, added_by), (at.0, &[at.1]), &error);
            }
        }
    }
}

/// When the text of a script is asked for its `settings`, which runs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asks {
    /// Before the job begins, so the command that starts it refuses a wrong setting. Not for a thread that serves calls.
    Now,
    /// By the job, which fails for a wrong one: whoever begins it goes on at once.
    InJob,
}

/// [begin] for a command that answers for the settings it got.
fn part<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, on: On<Scripted>) -> Reply<JobId> {
    begin(session, input, (on, Asks::Now))
}

/// [begin] for a part whose settings were taken before: a new text, another run, a project's recipe.
fn part_later<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, on: On<Scripted>) -> Reply<JobId> {
    begin(session, input, (on, Asks::InJob))
}

/// Runs the script of `on` over `input`'s run alone, a part of its lane, in place of the result before; one that waits
/// is not run.
fn begin<H: Host>((session, actor): (&Arc<H>, ActorId), input: TrackRef, ((lane, span, on), asks): (On<Scripted>, Asks)) -> Reply<JobId> {
    let captures = session.tapes().captures().clone();
    if !reads(captures.store(), input) {
        return Err(CallError::Api(SessionError::NotSeries));
    }
    let source = session.script(on.settings.script).map_err(|why| match why {
        NoScript::Unknown => settings_refused("the project has no such script"),
        NoScript::NoLanguage(why) => Error::unavailable(why).into(),
    })?;
    let values = if source.waits || asks == Asks::InJob {
        None
    } else {
        let go = Arc::new(|| Go::On);
        Some(values(&source, on.settings.settings.as_str(), go).map_err(|why| settings_refused(&why))?)
    };
    let window = span::window(&**session, &captures, input, span).ok_or_else(span::uncovered)?;
    let Ok((job, stop)) = session.work().jobs().start(KIND.path, actor, KIND.phase) else {
        return Err(CallError::Api(SessionError::Limit {
            limit: LimitError::TooMany { max: sw_session_api::JOBS_MAX as u32 },
        }));
    };
    let task = Task {
        input,
        lane,
        settings: on.settings,
        source,
        values,
        window,
        job,
        stop,
    };
    let output = match list_part(session, &captures, (&task, span)) {
        Ok(output) => output,
        Err(error) => {
            session.work().jobs().end(job, Ended::Cancelled);
            return Err(error);
        }
    };
    if task.source.waits {
        session.work().jobs().end(job, Ended::Failed(WAITS));
        session.note(ChangeKind::Jobs);
        return Ok(job);
    }
    spawn((session, actor), captures, task, output);
    Ok(job)
}

/// The values a call of `source` gets: those its `settings` name, some replaced by `given`, an object of JSON.
/// Runs the text while `go` lets it.
fn values(source: &Source, given: &str, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<Value, String> {
    let own = source.language.settings(&source.text, &Limits::default(), go);
    let own = own.map_err(|fault| format!("the script's own settings: {fault}"))?;
    sw_script::analysis::settings(&own, given).map_err(|error| error.to_string())
}

/// Gives the job of `task` its part of the lane, over `span`: the run it shows. A part that is there keeps what it
/// shows, and a new one shows an empty track.
fn list_part<H: Host>(session: &Arc<H>, captures: &Captures, (task, span): (&Task, Option<TimeRange>)) -> Reply<RunId> {
    let at = (task.input, task.lane);
    let runs = (!task.source.waits).then(|| task.stop.clone());
    let begun = |part: &mut Scripted| {
        part.settings = task.settings.clone();
        part.begun((task.source.revision, task.source.waits));
    };
    if let Some(shown) = whole::take_over(&KIND, &**session, (at, span), (task.job, runs.clone()), begun) {
        return Ok(shown.run);
    }
    let empty = MadeTrack {
        name: task.source.name.clone(),
        data: MadeData::Items(Vec::new()),
    };
    let written = task.write((&**session, captures), (vec![empty], ScriptRevision(0)), true);
    let written = written.map_err(|error| wire_weaver::call::Error::internal(error.to_string()))?;
    let output = written.output();
    let mut settings = Scripted::new(task.settings.clone());
    begun(&mut settings);
    let shown = written.show(captures.store(), &[task.window.range]);
    let shown = shown.map_err(|error| wire_weaver::call::Error::internal(error.to_string()).into());
    let listed = shown.and_then(|()| whole::add(&KIND, &**session, New { at, span, settings, output }, (task.job, runs)));
    if let Err(error) = listed {
        whole::drop_run(captures, output.run);
        return Err(error);
    }
    Ok(output.run)
}

/// One job: a script over one run.
struct Task {
    input: TrackRef,
    lane: ResultLane,
    settings: ScriptedSettingsOwned,
    source: Source,
    /// The settings its call gets; `None` until its job asked the script for them.
    values: Option<Value>,
    window: Window,
    job: JobId,
    stop: Stop,
}

impl Task {
    /// Writes `made`, with the text of `revision`, as a run of its own; the `last` of the job is kept as the setting says.
    fn write<H: Host>(
        &self,
        (session, captures): (&H, &Captures),
        (made, revision): (Vec<MadeTrack>, ScriptRevision),
        last: bool,
    ) -> Result<write::Written, write::Unwritten> {
        let settings = write::SettingsOwned {
            script: self.settings.script,
            revision,
            settings: self.settings.settings.as_str().to_owned(),
            lane: self.lane,
            span: self.window.read,
        };
        let target = write::Target {
            captures,
            input: self.input,
            range: self.window.range,
            settings: &settings,
        };
        let options = whole::options(&KIND, (session, captures), (self.input, last));
        write::write(&target, options, made, &|| self.stop.asked())
    }

    /// Where the job's result shows; the `last` one over all of an input that ended shows over what that covers.
    fn ranges(&self, captures: &Captures, last: bool) -> Vec<Option<eventfull_core::ClockSpan>> {
        if last && self.window.read.is_none() {
            let covered = whole::covered(captures, self.input);
            if !covered.is_empty() {
                return covered.into_iter().map(Some).collect();
            }
        }
        vec![self.window.range]
    }

    /// What the script asks before each step: whether the job was asked to stop.
    fn go(&self) -> Arc<dyn Fn() -> Go + Send + Sync> {
        let stop = self.stop.clone();
        Arc::new(move || if stop.asked() { Go::End } else { Go::On })
    }

    /// The settings its calls get; `None` once the job is asked to stop.
    ///
    /// # Errors
    ///
    /// Why the script's `settings` fail, or do not take those of the lane.
    fn values(&mut self) -> Result<Option<Value>, String> {
        let values = match self.values.take() {
            Some(values) => Ok(values),
            None => values(&self.source, self.settings.settings.as_str(), self.go()),
        };
        if self.stop.asked() { Ok(None) } else { values.map(Some) }
    }

    /// Calls the script with `values` over what the input holds now: the tracks it makes; `None` once the job is asked to stop.
    ///
    /// # Errors
    ///
    /// Why the input does not read, or the script's error with its line.
    fn call(&self, captures: &Captures, values: &Value) -> Result<Option<Vec<MadeTrack>>, String> {
        let samples = StoreSamples::open(captures, self.input, self.window.read).map_err(|error| error.to_string())?;
        let samples = Arc::new(samples);
        let input: Arc<dyn Samples> = Arc::clone(&samples) as Arc<dyn Samples>;
        let limits = Limits { steps_max: Count::new(STEPS_MAX), ..Limits::default() };
        let made = self.source.language.analyse(&self.source.text, &input, values, &limits, self.go());
        if self.stop.asked() {
            return Ok(None);
        }
        // what a script made of samples that did not read is no result, and its error only follows from them
        if let Some(error) = samples.failure() {
            return Err(format!("the input does not read: {error}"));
        }
        let made = made.map_err(|fault| fault.to_string())?;
        match made.len() {
            0 => Err("`analyse` made no track: call track(name) for items, or track(name, unit) for values".to_owned()),
            1..=sw_session_api::SCRIPT_TRACKS_MAX => Ok(Some(made)),
            _ => Err(format!("`analyse` made more than {} tracks", sw_session_api::SCRIPT_TRACKS_MAX)),
        }
    }
}

/// Starts the task that runs `task` of `actor`, whose part shows `output`; a task that cannot start fails the job.
fn spawn<H: Host>((session, actor): (&Arc<H>, ActorId), captures: Captures, task: Task, output: RunId) {
    let (id, host, held) = (task.job, Arc::clone(session), captures.clone());
    let work = Box::pin(async move {
        run(&*host, &captures, (task, output)).await;
        H::job_ended(&host, actor);
    });
    if let Err(error) = session.spawn(KIND.task, work) {
        analysis::failed(&KIND, &error);
        finish((&**session, &held), (id, output), Err("no task started".to_owned()));
        return;
    }
    session.note(ChangeKind::Jobs);
}

/// Runs `task`, whose part shows `output`, to its end and says how it ended.
async fn run<H: Host>(session: &H, captures: &Captures, (mut task, mut output): (Task, RunId)) {
    let ended = match task.values() {
        Ok(Some(values)) => rounds(session, captures, (&task, &values, &mut output)).await,
        Ok(None) => Ok(false),
        Err(why) => Err(why),
    };
    if let Err(why) = &ended {
        log_failed(why);
    }
    finish((session, captures), (task.job, output), ended);
}

/// Tells the app's own log `why` a call failed.
fn log_failed(why: &str) {
    logweaver_marks::warn!(
        name: "script.analysis_failed",
        "an analysis script failed: {why}",
        why: str = bounded::<LOGGED_MAX>(why).as_str()
    );
}

/// Ends job `job`, whose part shows `output`: `true` with all its work done, `false` once it was asked to stop, or why
/// it failed.
fn finish<H: Host>((session, captures): (&H, &Captures), (job, output): (JobId, RunId), ended: Result<bool, String>) {
    let (came, how) = match &ended {
        Ok(true) => (Came::Done, Ended::Done),
        Ok(false) => (Came::Stopped, Ended::Cancelled),
        Err(why) => (Came::Failed, Ended::Failed(why)),
    };
    // one that gets its place back is of a text that gave nothing now: it is not tried by itself again
    let tried = whole::of_job(&KIND, session, job, |part: &Scripted| part.tried);
    let tell = |part: &mut Scripted| part.tried = tried.unwrap_or(part.tried);
    whole::end(&KIND, (session, captures), (job, output, came), (|part: &Scripted| part.made.is_none(), tell));
    session.work().jobs().end(job, how);
    session.note(ChangeKind::Jobs);
}

/// Calls the script of `task` with `values` until its input is all there: `true`; `false` once the job is asked to stop. While the input
/// is recorded it is called again when that holds more, at most once in [Tries::pause], also after an error: more samples
/// may be what it lacks. `output` is what its part shows.
async fn rounds<H: Host>(session: &H, captures: &Captures, (task, values, output): (&Task, &Value, &mut RunId)) -> Result<bool, String> {
    let mut live = Live::of(captures, task.input, task.window.read.map(TickSpan::end));
    let mut tries = Tries::default();
    loop {
        if task.stop.asked() {
            return Ok(false);
        }
        // both before the call: what comes while the script runs is read by the next
        let grows = live.grows(session, captures);
        let pause = session.pause(tries.pause());
        let phase = match try_once(session, captures, (task, values, &mut *output), !grows) {
            Ok(true) if grows => {
                tries.worked();
                FOLLOWING.to_owned()
            }
            Err(why) if grows => {
                tries.failed();
                log_failed(&why);
                failing(&why)
            }
            ended => return ended,
        };
        session.work().jobs().progress(task.job, analysis::Done::bounded(1000).unbounded(), &phase);
        session.note(ChangeKind::Jobs);
        live.more(captures, &task.stop, pause).await;
    }
}

/// Calls the script of `task` with `values` over what its input holds now, for the `last` time or not, and shows what it made: `false`
/// once the job is asked to stop.
fn try_once<H: Host>(
    session: &H,
    captures: &Captures,
    (task, values, output): (&Task, &Value, &mut RunId),
    last: bool,
) -> Result<bool, String> {
    match task.call(captures, values)? {
        Some(made) => show(session, captures, (task, output), (made, last)),
        None => Ok(false),
    }
}

/// Writes `made`, the `last` of the job or not, and shows it in place of `output`: whether the part is still the job's.
fn show<H: Host>(
    session: &H,
    captures: &Captures,
    (task, output): (&Task, &mut RunId),
    (made, last): (Vec<MadeTrack>, bool),
) -> Result<bool, String> {
    let revision = task.source.revision;
    let written = match task.write((session, captures), (made, revision), last) {
        Ok(written) => written,
        Err(write::Unwritten::Stopped) => return Ok(false),
        Err(error) => return Err(error.to_string()),
    };
    let new = written.output();
    if let Err(error) = written.show(captures.store(), &task.ranges(captures, last)) {
        whole::drop_run(captures, new.run);
        return Err(format!("the result does not show: {error}"));
    }
    let listed = whole::swap(&KIND, (session, captures), task.job, (new, written.items.get()), |part| {
        part.made = Some(MadeWith { revision, settings: task.settings.clone() });
        part.more = written.tracks.iter().skip(1).copied().collect();
    });
    if listed {
        *output = new.run;
    } else {
        whole::drop_run(captures, new.run);
    }
    Ok(listed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(json: &str) -> ScriptedSettingsOwned {
        ScriptedSettingsOwned {
            script: ScriptId(1),
            settings: MaxLen::new(json.to_owned()).expect("short"),
        }
    }

    fn part(made: u32, tried: u32) -> Scripted {
        let made = MadeWith { revision: ScriptRevision(made), settings: settings("") };
        Scripted {
            made: Some(made),
            tried: ScriptRevision(tried),
            ..Scripted::new(settings(""))
        }
    }

    fn revision(number: u32) -> ScriptRevision {
        ScriptRevision(number)
    }

    #[test]
    fn a_new_text_makes_a_result_stale_and_is_run_once() {
        let part = part(3, 3);
        assert!(!part.is_behind((revision(3), false)), "it is of that text");
        assert!(part.is_behind((revision(4), false)), "the text changed");
        let tried = Scripted { tried: revision(4), ..part };
        assert!(!tried.is_behind((revision(4), false)), "a text that failed is not run again before it changes");
        assert!(tried.is_behind((revision(5), false)), "the next text is");
    }

    #[test]
    fn a_result_of_other_settings_is_stale() {
        let part = Scripted { settings: settings("{\"level\":1}"), ..part(3, 3) };
        assert_eq!(part.revision(), revision(0), "no text's revision, so it differs from the script's");
    }

    #[test]
    fn a_lane_says_once_that_its_script_waits() {
        let mut told = part(3, 3);
        assert!(told.is_behind((revision(4), true)), "its lane is to say so");
        told.begun((revision(4), true));
        assert!(!told.is_behind((revision(4), true)), "it did");
        assert!(told.is_behind((revision(4), false)), "the first Run starts it");
    }

    #[test]
    fn parts_of_one_lane_have_the_same_settings_whatever_they_made() {
        assert!(part(1, 1) == part(7, 9), "the revision is not a setting");
        assert!(Scripted::new(settings("{}")) != part(1, 1), "the settings are");
    }

    #[test]
    fn a_record_with_no_revision_holds_nothing_made() {
        let record = |revision| write::SettingsOwned {
            script: ScriptId(1),
            revision: ScriptRevision(revision),
            settings: String::new(),
            lane: ResultLane(2),
            span: None,
        };
        let (lane, part) = of_record(record(0)).expect("short settings");
        assert_eq!((lane, part.made), (ResultLane(2), None), "an empty lane");
        let (_, part) = of_record(record(5)).expect("short settings");
        assert_eq!((part.revision(), part.tried), (revision(5), revision(5)), "a result of revision 5");
    }
}
