//! What a check says of its result: how it went, and whether that is still of what is there now.

use super::lane::lies_in;
use super::read::read;
use super::{Check, NO_SCRIPT, WAITS, ticks};
use crate::check_runs::{CheckRuns, Why};
use crate::check_said::{Said, error, summed};
use crate::host::{Analysed, TrackHost};
use sw_analyses_api::ScriptedInfoOwned;
use sw_api_types::RunId;
use sw_capture::ClockPlace;
use sw_script_api::{CheckFoundOwned, NotRunWhy, ScriptInfoOwned, ScriptRevision};
use sw_scripts::ScriptedSession as _;
use sw_session_api::{JobId, JobStateOwned};

/// A check with what is known of it.
pub(super) struct Seen<'a> {
    pub(super) check: &'a Check,
    /// Its script as it is now; `None` once it is gone.
    pub(super) script: Option<&'a ScriptInfoOwned>,
    pub(super) analysed: &'a Analysed,
    /// Whether it waited to be started when `analysed` was read.
    pub(super) waits: bool,
    /// The parts of its result, one per run.
    pub(super) parts: Vec<&'a ScriptedInfoOwned>,
}

/// What the check of `seen` found, and whether that is of older data, another text or other settings.
pub(super) fn judged<H: TrackHost>(session: &H::Session, runs: &CheckRuns, seen: &Seen<'_>) -> (CheckFoundOwned, bool) {
    if let Some(found) = under_way(runs, seen) {
        return (found, false);
    }
    let made: Vec<_> = seen.parts.iter().copied().filter(|part| part.revision != ScriptRevision(0)).collect();
    if made.is_empty() {
        let none = seen
            .script
            .map_or_else(|| error(NO_SCRIPT), |_| CheckFoundOwned::NotRun { why: not_run(runs, seen) });
        return (none, false);
    }
    let mut all = Vec::with_capacity(made.len());
    for part in made {
        match said::<H>(session, runs, part) {
            Ok(said) => all.push((said, place::<H>(session, part.output.run))),
            Err(why) => return (error(&format!("its result does not read: {why}")), false),
        }
    }
    (summed(&all), is_stale::<H>(session, runs, seen))
}

/// Why the check of `seen`, which has no result and does not run, has none.
fn not_run(runs: &CheckRuns, seen: &Seen<'_>) -> NotRunWhy {
    let entry = seen.check.entry;
    let started = runs.started().get(&entry).map(|started| started.job);
    let jobs = seen.parts.iter().filter_map(|part| part.job).chain(started);
    let was_cancelled = |job| seen.analysed.job(job).is_some_and(|job| job.state == JobStateOwned::Cancelled);
    if !seen.check.is_on {
        NotRunWhy::Off
    } else if runs.was_stopped(entry) || jobs.into_iter().any(was_cancelled) {
        NotRunWhy::Stopped
    } else if started.is_some() || !seen.parts.is_empty() {
        NotRunWhy::NoResult
    } else {
        NotRunWhy::NotAsked
    }
}

/// What the check of `seen` says before its result counts: it runs, did not start or failed.
fn under_way(runs: &CheckRuns, seen: &Seen<'_>) -> Option<CheckFoundOwned> {
    if seen.waits {
        return Some(CheckFoundOwned::Running);
    }
    if let Some(why) = runs.refused(seen.check.entry, seen.check.version) {
        return Some(match why {
            Why::Empty => CheckFoundOwned::Nothing,
            Why::Error(why) => error(&why),
        });
    }
    let jobs = seen.parts.iter().filter_map(|part| seen.analysed.job(part.job?));
    let mut failed = None;
    for job in jobs {
        match &job.state {
            JobStateOwned::Running => return Some(CheckFoundOwned::Running),
            JobStateOwned::Failed { error } => failed = failed.or(Some(error.as_str())),
            _ => {}
        }
    }
    let waits = seen.script.is_some_and(|script| script.waits);
    failed.map(|why| error(if waits { WAITS } else { why }))
}

/// Whether the analyses know the result of `seen` to be of something else than what is there now.
fn is_stale<H: TrackHost>(session: &H::Session, runs: &CheckRuns, seen: &Seen<'_>) -> bool {
    let check = seen.check;
    let began = runs.started().get(&check.entry).map(|started| started.ticks);
    if began.is_some_and(|began| began != ticks::<H>(session, check.track, check.range)) {
        return true;
    }
    let revision = seen.script.map(|script| script.revision);
    // one that was stopped did not read all there was
    let is_stopped = |part: &ScriptedInfoOwned| {
        let job = part.job.and_then(|job| seen.analysed.job(job));
        job.is_some_and(|job| job.state == JobStateOwned::Cancelled)
    };
    let is_other = |part: &ScriptedInfoOwned| Some(part.revision) != revision || part.settings != check.settings || is_stopped(part);
    if seen.parts.iter().any(|part| is_other(part)) {
        return true;
    }
    let store = session.tapes().captures().store().clone();
    // what does not read is not known to be of now
    let Ok(timeline) = store.timeline() else { return true };
    let shown = timeline.layers(check.track.track).iter().map(|layer| layer.run);
    if lacks_a_run::<H>(session, seen, shown) {
        return true;
    }
    seen.parts.iter().any(|part| {
        timeline
            .stale(part.output.track)
            .map_or(true, |stale| stale.iter().any(|input| input.run == part.output.run))
    })
}

/// Whether one of the runs `shown` on the track, such as a file placed there later, lies in the stretch and has no part in
/// the result.
fn lacks_a_run<H: TrackHost>(session: &H::Session, seen: &Seen<'_>, shown: impl Iterator<Item = RunId>) -> bool {
    let is_read = |run: RunId| seen.parts.iter().any(|part| part.input.run == run);
    // a result lies where the recording it comes from does
    let recording = |run: RunId| seen.check.lane.as_ref().and_then(|lane| lane.recording_of(run)).unwrap_or(run);
    shown
        .filter(|run| !is_read(*run))
        .any(|run| lies_in::<H>(session, recording(run), seen.check.range))
}

/// The job that makes, or made, the result of `seen` over the lane of an analysis as both are now; `None` where the check
/// is to start.
pub(super) fn stands<H: TrackHost>(session: &H::Session, runs: &CheckRuns, seen: &Seen<'_>) -> Option<JobId> {
    let check = seen.check;
    check.lane.as_ref()?;
    let part = seen.parts.iter().find(|part| part.input == check.track)?;
    let job = part.job?;
    if part.settings != check.settings || part.span != Some(check.range) {
        return None;
    }
    let is_done = seen.analysed.job(job)?.state == JobStateOwned::Done;
    let is_whole = is_done && !is_stale::<H>(session, runs, seen);
    (is_whole || seen.analysed.runs(job)).then_some(job)
}

/// Where the clock of `run` sits on the session's; as that one itself for a run with no place there.
fn place<H: TrackHost>(session: &H::Session, run: RunId) -> ClockPlace {
    let captures = session.tapes().captures().clone();
    captures.place_of(run).ok().flatten().map_or(ClockPlace::SESSION, |place| place.at)
}

/// What the finished result `part` says, read once.
fn said<H: TrackHost>(session: &H::Session, runs: &CheckRuns, part: &ScriptedInfoOwned) -> Result<Said, String> {
    if let Some(said) = runs.said(part.output.run) {
        return Ok(said);
    }
    let said = read::<H>(session, part)?;
    runs.keep_said(part.output.run, said.clone());
    Ok(said)
}
