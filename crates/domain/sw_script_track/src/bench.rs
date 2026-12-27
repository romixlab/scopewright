//! A bench run (SCR-13): the scripts of a span run against the devices at their distances from its start, while a new
//! recording is made. Nobody promises exact times: each step's lateness is measured, and one past the limit ends the run.

mod going;
mod plan;

use crate::area::{EntriesArea, Reply};
use crate::stage::TrackHost;
use crate::track::{By, Track};
use going::BenchRun;
use plan::{Step, plan};
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, ProjectKey};
use sw_api::Caller;
use sw_api_types::{ActorId, ActorKind, RunId, SessionTime, TimeRange};
use sw_capture_api::{CaptureError, RecordErrorOwned, RecordOntoOwned, RecordSpecOwned};
use sw_script::check::message;
use sw_script_api::{BenchReportOwned, BenchStateOwned, BenchStepOwned, EntriesError};
use sw_scripts::ScriptedSession;
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_session_host::nudge::Nudge;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// How long after the recording began the span starts, so that the first script can stand ready.
const LEAD: Nanos<i64> = Nanos::new(200_000_000);
/// The name of the task of a bench run.
const BENCH_TASK: &str = "sw-script-bench";

/// The bench run of a project: the one that goes on, and how the last one went.
#[derive(Debug, Default)]
pub(crate) struct Bench {
    state: Mutex<State>,
    /// Wakes the task of the run.
    nudge: Nudge,
}

#[derive(Debug, Default)]
struct State {
    /// Whose run goes on; `None` while none does.
    by: Option<ActorId>,
    is_stopped: bool,
    told: Option<Told>,
}

/// What [report] tells.
#[derive(Clone, Debug)]
struct Told {
    span: TimeRange,
    late_max: Millis<u32>,
    state: BenchStateOwned,
    run: Option<RunId>,
    steps: Vec<BenchStepOwned>,
}

impl Bench {
    /// Stops the run that goes on.
    pub(crate) fn stop(&self) {
        {
            let mut state = locked(&self.state);
            state.is_stopped = state.by.is_some();
        }
        self.nudge.nudge();
    }

    /// Stops the run that goes on when `actor` asked for it.
    pub(crate) fn stop_of(&self, actor: ActorId) {
        let is_theirs = locked(&self.state).by == Some(actor);
        if is_theirs {
            self.stop();
        }
    }

    /// Whether a run goes on: play starts no entry of the project meanwhile.
    pub(crate) fn holds(&self) -> bool {
        locked(&self.state).by.is_some()
    }

    fn is_stopped(&self) -> bool {
        locked(&self.state).is_stopped
    }

    /// Takes the bench for a run of `by`; false while one goes on.
    fn take(&self, by: ActorId) -> bool {
        let mut state = locked(&self.state);
        if state.by.is_some() {
            return false;
        }
        (state.by, state.is_stopped) = (Some(by), false);
        true
    }

    /// Gives the bench back. A run that did not say how it ended was cut off.
    fn free(&self) {
        let mut state = locked(&self.state);
        (state.by, state.is_stopped) = (None, false);
        if let Some(told) = &mut state.told
            && told.state == BenchStateOwned::Running
        {
            told.state = BenchStateOwned::Stopped;
        }
    }

    /// Changes what is told of the run.
    fn tell(&self, change: impl FnOnce(&mut Told)) {
        if let Some(told) = &mut locked(&self.state).told {
            change(told);
        }
    }
}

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
    let cx = area.host.context(by.connection, project);
    let api = area.host.caller(&cx);
    let steps = plan(area, (&cx, &api), (&*session, by), span).await?;
    if steps.is_empty() {
        return Err(CallError::Api(EntriesError::NoSpan));
    }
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
        session: Arc::clone(&session),
        track: Arc::clone(&track),
        claim: Some(claim),
        project,
        by,
        api: api.clone(),
        run,
        zero: later(since, LEAD),
        late_max,
        steps,
    };
    if let Err(error) = area.host.tasks().spawn(BENCH_TASK, Box::pin(bench.go())) {
        track.bench.tell(|told| told.state = failed(&error.to_string()));
        session.note(ChangeKind::Scripts);
        // the spawn's error is the one to tell; a recording that goes on shows in the window
        api.capture().stop(&api.cx(), None).await.ok();
        return Err(Error::unavailable(format!("the bench run did not start: {error}")).into());
    }
    Ok(())
}

/// For whom the run that `cx` asks for goes, and who that is. A script ends before the run does, so its run is that of who
/// started the script.
fn asker<H: TrackHost>(host: &H, cx: &CallContext) -> Result<(By, ActorId), Error> {
    let actors = host.actors();
    let me = actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    let Some(starter) = host.scripting().runs.starter_of(me.id) else {
        let by = By {
            connection: connection(cx),
            is_agents: me.kind != ActorKind::Person,
        };
        return Ok((by, me.id));
    };
    let is_theirs = |connection: &Connection| actors.me(*connection).is_ok_and(|me| me.id == starter);
    let found = actors.connections().into_iter().find(is_theirs);
    let connection = found.ok_or_else(|| Error::denied("who started the script is gone"))?;
    let is_person = actors.get(starter).is_some_and(|starter| starter.kind == ActorKind::Person);
    Ok((By { connection, is_agents: !is_person }, starter))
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

#[cfg(test)]
mod tests {
    use super::Bench;
    use sw_api_types::ActorId;

    #[test]
    fn a_bench_takes_one_run_and_stops_it_for_its_own_actor() {
        let bench = Bench::default();
        let (mine, other) = (ActorId(1), ActorId(2));
        bench.stop();
        assert!(bench.take(mine) && !bench.is_stopped(), "a stop before it means another run");
        assert!(!bench.take(other), "one goes on");
        bench.stop_of(other);
        assert!(!bench.is_stopped());
        bench.stop_of(mine);
        assert!(bench.is_stopped() && bench.holds(), "it holds until it ended");
        bench.free();
        assert!(!bench.holds() && bench.take(other));
    }
}
