//! A bench run (SCR-13): the scripts of a span run against the devices at their distances from its start, while a new
//! recording is made. Nobody promises exact times: each step's lateness is measured, and one past the limit ends the run.

mod going;
mod plan;

use crate::bench_state::Told;
use crate::entries::{EntriesArea, Reply};
use crate::host::TrackHost;
use crate::stage::still_here;
use crate::track::{By, NotStarted, Track};
use going::BenchRun;
use plan::{Step, plan};
use std::sync::Arc;
use sw_actors::{Connection, ProjectKey};
use sw_api::Caller;
use sw_api_types::{ActorId, ActorKind, RunId, SessionTime, TimeRange};
use sw_capture_api::{CaptureError, RecordErrorOwned, RecordOntoOwned, RecordSpecOwned};
use sw_script::check::message;
use sw_script_api::{BenchReportOwned, BenchStateOwned, EntriesError};
use sw_scripts::ScriptedSession;
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// How long after the recording began the span starts, so that the first script can stand ready.
const LEAD: Nanos<i64> = Nanos::new(200_000_000);
/// The name of the task of a bench run.
const BENCH_TASK: &str = "sw-script-bench";

/// The bench of a project, taken for one run and given back when this is dropped.
struct Claim(Arc<Track>);

impl Claim {
    /// Takes the bench of `track` for `by`; refused while another project's or its own is taken, because two runs could
    /// drive one device.
    fn new<H: TrackHost>(host: &H, project: ProjectKey, by: ActorId) -> Reply<Self> {
        let runs = || CallError::Api(EntriesError::BenchRuns);
        let track = host.tracks().of(project);
        if !track.bench.take(by) {
            return Err(runs());
        }
        // taken first: of two that start at once none misses the other
        let claim = Self(track);
        let others = host.sessions().into_iter().map(|session| session.key()).filter(|key| *key != project);
        for other in others {
            if host.tracks().of(other).bench.holds() {
                return Err(runs());
            }
        }
        Ok(claim)
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.0.bench.free();
    }
}

/// How the last bench run of the project of `track` went, or goes.
pub(crate) fn report(track: &Track) -> Option<BenchReportOwned> {
    let told = locked(&track.bench.state).told.clone()?;
    Some(BenchReportOwned {
        span: told.span,
        late_max: told.late_max,
        state: told.state,
        run: told.run,
        steps: MaxLen::new(told.steps).expect("a run has at most ENTRIES_MAX steps"),
    })
}

/// How the last bench run of `session` went, or goes, for a window; `None` before the first.
pub fn reported<H: TrackHost>(host: &H, session: &H::Session) -> Option<BenchReportOwned> {
    report(&host.tracks().of(session.key()))
}

/// Runs the entries of `span` against the devices while a new recording is made. Answers once that records; the steps
/// follow in a task of their own.
pub(crate) async fn start<H: TrackHost>(area: &EntriesArea<'_, H>, cx: &CallContext, span: TimeRange, late_max: Millis<u32>) -> Reply<()> {
    if span.start >= span.end {
        return Err(CallError::Api(EntriesError::NoSpan));
    }
    let session = area.host.session_of(cx)?;
    let project = session.key();
    let (by, asker) = asker(&**area.host, cx)?;
    let claim = Claim::new(&**area.host, project, asker)?;
    let is_recording = session.tapes().recording().is_some();
    if is_recording {
        return Err(CallError::Api(EntriesError::AlreadyRecords));
    }
    let cx = area.host.context(by.who.connection, project);
    let api = area.host.caller(&cx);
    let steps = plan(area, (&cx, &api), (&*session, by), span).await?;
    if steps.is_empty() {
        return Err(CallError::Api(EntriesError::NoSpan));
    }
    // the plan was read meanwhile
    is_here(&**area.host, by).map_err(|why| Error::denied(why))?;
    let track = Arc::clone(&claim.0);
    locked(&track.bench.state).told = Some(Told {
        span,
        late_max,
        state: BenchStateOwned::Running,
        run: None,
        steps: steps.iter().map(Step::told).collect(),
    });
    session.note(ChangeKind::Scripts);
    let begun = record(&*session, &api).await;
    let (run, since) = begun.inspect_err(|error| {
        track.bench.tell(|told| told.state = failed(&format!("no recording started: {error}")));
        session.note(ChangeKind::Scripts);
    })?;
    track.bench.tell(|told| told.run = Some(run));
    let bench = BenchRun {
        host: Arc::clone(area.host),
        session,
        track,
        claim: Some(claim),
        project,
        by,
        api,
        run,
        zero: later(since, LEAD),
        late_max,
        steps,
    };
    launch(bench).await
}

/// Starts the task of `bench`. Where that fails, the run says so and its recording ends.
async fn launch<H: TrackHost>(bench: BenchRun<H>) -> Reply<()> {
    let (host, session) = (Arc::clone(&bench.host), Arc::clone(&bench.session));
    let (track, api) = (Arc::clone(&bench.track), bench.api.clone());
    let Err(error) = host.tasks().spawn(BENCH_TASK, Box::pin(bench.go())) else {
        return Ok(());
    };
    track.bench.tell(|told| told.state = failed(&error.to_string()));
    session.note(ChangeKind::Scripts);
    // the spawn's error is the one to tell; a recording that goes on shows in the window
    api.capture().stop(&api.cx(), None).await.ok();
    Err(Error::unavailable(format!("the bench run did not start: {error}")).into())
}

/// For whom the run that `cx` asks for goes, and who that is. A script ends before the run does, so its run is that of who
/// started the script.
fn asker<H: TrackHost>(host: &H, cx: &CallContext) -> Result<(By, ActorId), Error> {
    let actors = host.actors();
    let gone = || Error::denied("who asked for the run is gone");
    let who = actors.arrived(connection(cx)).ok_or_else(gone)?;
    let me = actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    let Some(starter) = host.scripting().runs.starter_of(me.id) else {
        let by = By { who, is_agents: me.kind != ActorKind::Person };
        return Ok((by, me.id));
    };
    let is_theirs = |connection: &Connection| actors.me(*connection).is_ok_and(|me| me.id == starter);
    let found = actors.connections().into_iter().find(is_theirs);
    let connection = found.ok_or_else(|| Error::denied("who started the script is gone"))?;
    let is_person = actors.get(starter).is_some_and(|starter| starter.kind == ActorKind::Person);
    let who = actors.arrived(connection).ok_or_else(gone)?;
    Ok((By { who, is_agents: !is_person }, starter))
}

/// Whether whoever the run is for is still there and may go on.
///
/// # Errors
///
/// Why not: nothing more is done in their name then.
fn is_here<H: TrackHost>(host: &H, by: By) -> Result<(), String> {
    still_here(host, by.who).map_err(|why| match why {
        NotStarted::Refused(why) => why,
        other => format!("{other:?}"),
    })
}

/// Starts a recording on a tape of its own from every source there is; its run and when it began.
async fn record<S: ScriptedSession>(session: &S, api: &Caller) -> Reply<(RunId, SessionTime)> {
    let spec = RecordSpecOwned { sources: None, onto: RecordOntoOwned::Own { name: None } };
    let started = api.capture().record(&api.cx(), spec).await.map_err(|error| match error {
        CallError::Api(RecordErrorOwned::Capture { error: CaptureError::Recording }) => CallError::Api(EntriesError::AlreadyRecords),
        error => Error::unavailable(error.to_string()).into(),
    })?;
    let recording = session.tapes().recording();
    let since = recording.filter(|(at, _)| at.run == started.run).map(|(_, since)| since);
    let since = since.ok_or_else(|| Error::unavailable("the recording ended as it began"))?;
    Ok((started.run, since))
}

fn failed(why: &str) -> BenchStateOwned {
    BenchStateOwned::Failed { why: message(why) }
}

/// `at` and `span` after it.
fn later(at: SessionTime, span: Nanos<i64>) -> SessionTime {
    SessionTime::new(Nanos::new(at.raw().saturating_add(span.get())))
}

/// How long after `from` `to` is.
fn between(from: SessionTime, to: SessionTime) -> Nanos<i64> {
    Nanos::new(to.raw().saturating_sub(from.raw()))
}
