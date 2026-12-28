//! Entries that check a recording without playing it (SCR-13).
//!
//! A check is an analysis script over the stretch of a track, so what runs it, keeps its result and tells that the
//! result is old are the session's analyses. This module starts them through the commands, at most [AT_ONCE_MAX] at once,
//! and says what each found. It keeps which lane it made for which entry; a result found in an opened project is known by
//! its track, settings and span.

mod again;
mod judge;
pub(crate) mod lane;
mod runs;
mod said;

pub use again::{LaneCheck, follow, reading, run_again};
pub use lane::ComputedPart;
pub(crate) use runs::CheckRuns;

use crate::area::{EntriesArea, Reply};
use crate::list::{Held, held};
use crate::stage::TrackHost;
use crate::track::{LOOK_EVERY, Track};
use judge::{Seen, judged, stands};
use lane::LaneRead;
use runs::{Lane, Started, Why};
use said::error;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use sw_actors::{Connection, ProjectKey};
use sw_api_types::{EntryRef, SessionTime, TimeRange, TrackRef};
use sw_script_api::{CheckFoundOwned, CheckResultOwned, ChecksOwned, ENTRIES_MAX, EntryPlace, EntryRuns, ScriptUse};
use sw_scripts::ScriptedSession as _;
use sw_session_api::{ChangeKind, JobId, JobInfoOwned, JobStateOwned, ScriptedInfoOwned, ScriptedSettingsOwned, SessionError};
use sw_session_host::calls::connection;
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// The name of the task that starts the checks.
const CHECKS_TASK: &str = "sw-script-checks";
/// Most checks at work at once.
const AT_ONCE_MAX: usize = 4;
/// What a check says whose script came with the project and never ran here.
const WAITS: &str = "waits for your yes: the script came with the project, and no one here wrote or ran it";
/// What a check says whose script was removed.
const NO_SCRIPT: &str = "its script is gone from the project";

/// What the analyses of a session know of its scripts' results.
#[derive(Debug, Default)]
pub struct Analysed {
    /// Every part of every lane of an analysis script.
    pub lanes: Vec<ScriptedInfoOwned>,
    /// The session's jobs.
    pub jobs: Vec<JobInfoOwned>,
}

impl Analysed {
    fn job(&self, id: JobId) -> Option<&JobInfoOwned> {
        self.jobs.iter().find(|job| job.id == id)
    }

    fn runs(&self, id: JobId) -> bool {
        self.job(id).is_some_and(|job| job.state == JobStateOwned::Running)
    }

    /// Whether job `id` works on what is there. One that did all of it and waits for a recording to go on does not.
    fn works(&self, id: JobId) -> bool {
        self.job(id).is_some_and(|job| job.state == JobStateOwned::Running && job.done.get() < 1_000)
    }
}

/// An entry that checks a stretch of a track.
#[derive(Clone, Debug)]
struct Check {
    entry: EntryRef,
    version: EntryRef,
    track: TrackRef,
    range: TimeRange,
    settings: ScriptedSettingsOwned,
    is_on: bool,
    /// The lane of an analysis it reads; `None` for a recorded track.
    lane: Option<LaneRead>,
}

impl Check {
    /// The check `held` of `session`, whose lanes have the parts `computed`; `None` for an entry that checks nothing, and
    /// for one whose track is gone.
    fn of<H: TrackHost>(held: Held, (session, computed): (&H::Session, &[ComputedPart])) -> Option<Self> {
        let Some(EntryPlace::OnTrack { track, range }) = held.place else {
            return None;
        };
        let lane = LaneRead::of(&held, computed);
        let now = lane.as_ref().and_then(|lane| lane.part::<H>(session, range));
        let track = now.map_or(track, |part| part.output);
        let script = held.script();
        (held.when.runs == EntryRuns::AsCheck).then_some(Self {
            entry: held.shown.id,
            version: held.shown.version,
            track,
            range,
            settings: ScriptedSettingsOwned { script, settings: held.shown.entry.settings },
            is_on: held.shown.entry.is_on,
            lane,
        })
    }

    /// Whether it is on and what it reads is there.
    fn may_run(&self) -> bool {
        self.is_on && self.why_gone().is_none()
    }

    /// Why it cannot run: its lane is gone.
    fn why_gone(&self) -> Option<String> {
        self.lane.as_ref().and_then(LaneRead::why_gone)
    }

    /// Whether `part` is what an analysis with the settings of this check left over the whole of its span, or over the
    /// part of it that holds data, as an opened project tells it.
    fn made(&self, part: &ScriptedInfoOwned, is_exact: bool) -> bool {
        let Some(span) = part.span else { return false };
        let TimeRange { start, end } = self.range;
        let fits = if is_exact {
            span == self.range
        } else {
            span.start >= start && span.end <= end && (span.start == start || span.end == end)
        };
        fits && part.input.track == self.track.track && part.settings == self.settings
    }
}

/// The checks of the project of `session`, by time.
fn checks<H: TrackHost>(host: &Arc<H>, session: &H::Session) -> Vec<Check> {
    let held = held::<H>(session);
    let computed = if held.iter().any(Held::is_on_lane) {
        host.computed(session)
    } else {
        Vec::new()
    };
    let check = |held| Check::of::<H>(held, (session, &computed));
    held.into_iter().take(ENTRIES_MAX).filter_map(check).collect()
}

/// Queues `entries` of `project` for `by`, and starts the task that runs them where none does.
fn queue<H: TrackHost>(
    host: &Arc<H>,
    project: ProjectKey,
    (entries, by): (impl Iterator<Item = EntryRef>, Connection),
) -> Result<(), Error> {
    let track = host.tracks().of(project);
    if !track.checks.queue(entries, by) {
        return Ok(());
    }
    let work = look_after(Arc::downgrade(host), project, track.clone());
    host.tasks().spawn(CHECKS_TASK, Box::pin(work)).map_err(|error| {
        track.checks.left();
        Error::unavailable(format!("no check starts: {error}"))
    })
}

/// Runs the checks of the caller's project, or those within `span`. It answers once they are queued.
#[expect(clippy::unused_async, reason = "the area awaits every command alike")]
pub(crate) async fn verify<H: TrackHost>(area: &EntriesArea<'_, H>, cx: &CallContext, span: Option<TimeRange>) -> Reply<()> {
    let session = area.host.session_of(cx)?;
    let is_within = |range: TimeRange| span.is_none_or(|span| span.start <= range.start && range.end <= span.end);
    let found = checks(area.host, &session);
    let asked = found.iter().filter(|check| check.may_run() && is_within(check.range));
    queue(area.host, session.key(), (asked.map(|check| check.entry), connection(cx)))?;
    session.note(ChangeKind::Scripts);
    Ok(())
}

/// Starts the queued checks of `project`, and tells the session as each ends, until none runs.
async fn look_after<H: TrackHost>(host: Weak<H>, project: ProjectKey, track: Arc<Track>) {
    let mut ran = HashSet::new();
    while let Some(wait) = round(&host, project, (&track, &mut ran)).await {
        wait.await;
    }
}

/// Starts what may start now; `ran` are the jobs that ran the round before. What to wait for before the next round;
/// `None` ends the task.
async fn round<H: TrackHost>(
    host: &Weak<H>,
    project: ProjectKey,
    (track, ran): (&Arc<Track>, &mut HashSet<JobId>),
) -> Option<BoxFuture<'static, ()>> {
    let open = host.upgrade().and_then(|host| {
        let session = host.session(project.session).filter(|session| session.key() == project)?;
        Some((host, session))
    });
    let Some((host, session)) = open else {
        track.checks.left();
        return None;
    };
    for (job, by) in track.checks.take_stops() {
        let api = host.caller(&host.context(by, project));
        // a job that ended meanwhile, or is forgotten, needs no stop
        api.session().jobs().cancel(&api.cx(), job).await.ok();
    }
    let at_work = |analysed: &Analysed| track.checks.started().values().filter(|started| analysed.works(started.job)).count();
    while track.checks.has_queued() && at_work(&host.analysed(&session)) < AT_ONCE_MAX {
        let Some((entry, by)) = track.checks.next(&computing(&host, &session)) else {
            break;
        };
        let how = begin(&host, &session, &track.checks, (entry, by)).await;
        track.checks.began(entry, how);
        session.note(ChangeKind::Scripts);
    }
    let analysed = host.analysed(&session);
    let runs: HashSet<_> = track
        .checks
        .started()
        .values()
        .map(|started| started.job)
        .filter(|job| analysed.runs(*job))
        .collect();
    if *ran != runs {
        session.note(ChangeKind::Scripts);
    }
    let is_over = runs.is_empty();
    *ran = runs;
    if is_over && track.checks.rests() {
        return None;
    }
    let next = host.clock().now().raw().saturating_add(LOOK_EVERY.get());
    Some(host.clock().sleep_until(SessionTime::new(Nanos::new(next))))
}

/// The checks whose lane is computed right now: they wait for its end.
fn computing<H: TrackHost>(host: &Arc<H>, session: &H::Session) -> HashSet<EntryRef> {
    let is_computing = |check: &Check| check.lane.as_ref().is_some_and(LaneRead::is_computing);
    checks(host, session).iter().filter(|check| is_computing(check)).map(|check| check.entry).collect()
}

/// Starts the check `entry` for `by`, on the lane it made before if that is there. `None` for one that is gone or off.
async fn begin<H: TrackHost>(
    host: &Arc<H>,
    session: &Arc<H::Session>,
    runs: &CheckRuns,
    (entry, by): (EntryRef, Connection),
) -> Option<Result<Started, (EntryRef, Why)>> {
    let all = checks(host, session);
    let check = all.iter().find(|check| check.entry == entry && check.may_run())?;
    let analysed = host.analysed(session);
    let lane = lanes_of(&all, &runs.started(), &analysed.lanes).remove(&entry);
    let parts: Vec<_> = lane.into_iter().flat_map(|lane| parts_of(&analysed.lanes, lane)).collect();
    let scripts = host.scripting().of_use(session.id(), ScriptUse::Analysis);
    let seen = Seen {
        check,
        script: scripts.iter().find(|info| info.script == check.settings.script),
        analysed: &analysed,
        waits: true,
        parts,
    };
    let api = host.caller(&host.context(by, session.key()));
    // what the lane it reads took along, as it was computed again, needs no second run
    let made = match stands::<H>(session, runs, &seen) {
        Some(job) => Ok(job),
        None => start(&api, check, seen.parts.first().copied()).await,
    };
    let job = match made {
        Ok(job) => job,
        Err(CallError::Api(SessionError::WrongParams)) => return Some(Err((check.version, Why::Empty))),
        Err(error) => return Some(Err((check.version, Why::Error(error.to_string())))),
    };
    let made = host.analysed(session).lanes.into_iter().find(|part| part.job == Some(job));
    let started = made.map(|part| Started {
        lane: (part.input.track, part.lane),
        job,
        by,
        ticks: ticks::<H>(session, check.track, check.range),
    });
    Some(started.ok_or_else(|| (check.version, Why::Error("its result was removed as it began".to_owned()))))
}

/// Starts `check` over the lane `part` is of, or over a new one.
async fn start(api: &sw_api::Caller, check: &Check, part: Option<&ScriptedInfoOwned>) -> Result<JobId, CallError<SessionError>> {
    let (cx, session) = (api.cx(), api.session());
    let (analyses, settings) = (session.analyses(), check.settings.clone());
    let Some(part) = part else {
        return analyses.start_span(&cx, check.track, check.range, settings.into()).await;
    };
    if part.span != Some(check.range) {
        let job = analyses.set_span(&cx, part.output.track, Some(check.range)).await?;
        if part.settings == settings {
            return Ok(job);
        }
    }
    analyses.start(&cx, check.track, Some(part.lane), settings.into()).await
}

/// `range` on the clock of the run of `track`; `None` where that has no place on the session's.
fn ticks<H: TrackHost>(session: &H::Session, track: TrackRef, range: TimeRange) -> Option<(i64, i64)> {
    let captures = session.tapes().captures().clone();
    let shift = captures.place_of(track.run).ok()??.shift.0;
    Some((range.start.raw().checked_sub(shift)?, range.end.raw().checked_sub(shift)?))
}

fn parts_of(lanes: &[ScriptedInfoOwned], lane: Lane) -> impl Iterator<Item = &ScriptedInfoOwned> {
    lanes.iter().filter(move |part| (part.input.track, part.lane) == lane)
}

/// The lane of each of `checks`: the one it was `started` on, else one that holds its result, each for one check.
fn lanes_of(checks: &[Check], started: &HashMap<EntryRef, Started>, lanes: &[ScriptedInfoOwned]) -> HashMap<EntryRef, Lane> {
    let mut found = HashMap::new();
    let mut taken = HashSet::new();
    for check in checks {
        let lane = started.get(&check.entry).map(|started| started.lane);
        if let Some(lane) = lane.filter(|lane| lane.0 == check.track.track && parts_of(lanes, *lane).next().is_some()) {
            taken.insert(lane);
            found.insert(check.entry, lane);
        }
    }
    for is_exact in [true, false] {
        for check in checks {
            if found.contains_key(&check.entry) {
                continue;
            }
            let free = lanes.iter().filter(|part| check.made(part, is_exact));
            let lane = free.map(|part| (part.input.track, part.lane)).find(|lane| !taken.contains(lane));
            if let Some(lane) = lane {
                taken.insert(lane);
                found.insert(check.entry, lane);
            }
        }
    }
    found
}

/// The checks of `session` and what each found last.
pub fn found<H: TrackHost>(host: &Arc<H>, session: &H::Session) -> ChecksOwned {
    let track = host.tracks().of(session.key());
    let (before, (checks, analysed)) = track.checks.read_then(|| {
        // a check names the run its lane has now: read before the queue, that may be older than the one it ran on
        let checks = checks(host, session);
        let analysed = if checks.is_empty() {
            Analysed::default()
        } else {
            host.analysed(session)
        };
        (checks, analysed)
    });
    if checks.is_empty() {
        return ChecksOwned { checks: MaxLen::default(), running: Count::new(0) };
    }
    let entries = checks.iter().map(|check| check.entry).collect();
    track.checks.keep(&before, &entries, &analysed.lanes);
    let scripts = host.scripting().of_use(session.id(), ScriptUse::Analysis);
    let lanes = lanes_of(&checks, &track.checks.started(), &analysed.lanes);
    let result = |check: &Check| {
        let script = scripts.iter().find(|info| info.script == check.settings.script);
        let parts = lanes.get(&check.entry).map(|lane| parts_of(&analysed.lanes, *lane).collect::<Vec<_>>());
        let seen = Seen {
            check,
            script,
            analysed: &analysed,
            waits: before.queued.contains(&check.entry),
            parts: parts.unwrap_or_default(),
        };
        let gone = check.why_gone().map(|why| (error(&why), false));
        let (found, is_stale) = gone.unwrap_or_else(|| judged::<H>(session, &track.checks, &seen));
        let no_script = || MaxLen::new("a script that is gone".to_owned()).expect("a short name");
        CheckResultOwned {
            entry: check.entry,
            name: script.map_or_else(no_script, |info| info.name.clone()),
            track: check.track,
            range: check.range,
            found,
            is_stale,
            lane: check.lane.as_ref().map(LaneRead::told),
        }
    };
    let results: Vec<_> = checks.iter().map(result).collect();
    let running = results.iter().filter(|result| result.found == CheckFoundOwned::Running).count();
    ChecksOwned {
        checks: MaxLen::new(results).expect("as many as ENTRIES_MAX at most"),
        running: Count::new(u32::try_from(running).expect("at most ENTRIES_MAX")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_api_types::{RunId, TrackId};
    use sw_script_api::{ScriptId, ScriptRevision};
    use sw_session_api::ResultLane;

    fn time(at: i64) -> SessionTime {
        SessionTime::new(Nanos::new(at))
    }

    fn range(start: i64, end: i64) -> TimeRange {
        TimeRange { start: time(start), end: time(end) }
    }

    fn track(id: u32) -> TrackRef {
        TrackRef {
            run: RunId { record: [1; 16], nonce: 1 },
            track: TrackId(id.into()),
        }
    }

    fn entry(ordinal: u64) -> EntryRef {
        EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal })
    }

    fn settings(json: &str) -> ScriptedSettingsOwned {
        ScriptedSettingsOwned {
            script: ScriptId(1),
            settings: MaxLen::new(json.to_owned()).expect("short"),
        }
    }

    fn check(id: u64, range: TimeRange, json: &str) -> Check {
        Check {
            entry: entry(id),
            version: entry(id),
            track: track(2),
            range,
            settings: settings(json),
            is_on: true,
            lane: None,
        }
    }

    fn part(lane: u32, span: TimeRange, json: &str) -> ScriptedInfoOwned {
        ScriptedInfoOwned {
            input: track(2),
            lane: ResultLane(lane),
            settings: settings(json),
            revision: ScriptRevision(1),
            job: None,
            written: Count::new(0),
            span: Some(span),
            output: track(100 + lane),
            more: MaxLen::default(),
        }
    }

    fn started(lane: u32) -> Started {
        Started {
            lane: (TrackId(2), ResultLane(lane)),
            job: JobId(lane),
            by: Connection(1),
            ticks: None,
        }
    }

    #[test]
    fn a_check_finds_its_result_again_and_none_shares_one() {
        let checks = [
            check(1, range(0, 10), "{}"),
            check(2, range(0, 10), "{}"),
            check(3, range(0, 10), "{\"low\":1}"),
        ];
        let lanes = [part(1, range(0, 10), "{}"), part(2, range(0, 8), "{}"), part(3, range(0, 10), "")];
        let found = lanes_of(&checks, &HashMap::new(), &lanes);
        assert_eq!(found.get(&entry(1)), Some(&(TrackId(2), ResultLane(1))));
        assert_eq!(found.get(&entry(2)), Some(&(TrackId(2), ResultLane(2))), "cut to where the data ends");
        assert_eq!(found.get(&entry(3)), None, "none was made with these settings");
    }

    #[test]
    fn a_lane_it_made_is_used_again_with_other_settings() {
        let checks = [check(1, range(5, 9), "{\"low\":2}")];
        let lanes = [part(4, range(0, 10), "{}")];
        let known = HashMap::from([(entry(1), started(4))]);
        assert_eq!(lanes_of(&checks, &known, &lanes).get(&entry(1)), Some(&(TrackId(2), ResultLane(4))));
        assert!(lanes_of(&checks, &known, &[]).is_empty(), "the lane was removed");
    }
}
