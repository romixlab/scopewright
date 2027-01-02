//! Entries armed for a recording (SCR-13): their scripts start with it, wait for what they look for, and end with it.
//!
//! The recording tells only that it began or ended ([recording]). One task per recording starts the scripts and tries
//! those again that found no free place among the runs. It also looks whether the recording still runs, so an end that
//! nobody told stops the scripts too.

use crate::arming::{PER_MINUTE_MAX, Place, Script};
use crate::engine::{Entry, Met};
use crate::entries::{EntriesArea, Reply};
use crate::host::TrackHost;
use crate::list::{Held, held};
use crate::on_item::{Of, Waiters, is_waiter};
use crate::stage::start_for;
use crate::track::{By, NotStarted, Track};
use core::ops::RangeInclusive;
use std::collections::VecDeque;
use std::sync::{Arc, Weak};
use sw_actors::{Connection, ProjectKey};
use sw_api_types::{ActorKind, RunId, SessionTime, TrackRef};
use sw_script_api::{ENTRIES_MAX, EntryPasses, EntryPlace, EntryRuns, SCRIPT_RUNS_MAX, ScriptRunId};
use sw_scripts::{ScriptHost, ScriptedSession};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// The name of the task that starts the scripts of a recording.
const ARM_TASK: &str = "sw-script-armed";
/// How often that task looks for a free place, and whether the recording still runs.
const LOOK_EVERY: Nanos<i64> = Nanos::new(100_000_000);
/// How often a script may act in a minute when its entry does not say.
const PER_MINUTE: u64 = 10;
/// How often the script of an entry may act in a minute where its settings do not say.
pub const ACTS_PER_MINUTE: Count<Item, u64> = Count::new(PER_MINUTE);
/// The most that the setting `per_minute` of an entry may say.
pub const ACTS_PER_MINUTE_MAX: Count<Item, u64> = Count::new(PER_MINUTE_MAX);
/// What an entry may say of that.
const PER_MINUTE_RANGE: RangeInclusive<u64> = 1..=PER_MINUTE_MAX;
/// The name of that setting.
const PER_MINUTE_SETTING: &str = "per_minute";

/// Whether the script of the caller may act on what it found now: at most as often in a minute as its entry says.
pub(crate) fn fire<H: TrackHost>(area: &EntriesArea<'_, H>, cx: &CallContext) -> Reply<bool> {
    let session = area.host.session_of(cx)?;
    let me = area.host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    let track = area.host.tracks().of(session.key());
    let (of, now) = (track.entry_of(me.id), area.host.clock().now());
    let may = track.armed.of_actor(me.id, of, |script| script.fire(now));
    let may = may.ok_or_else(|| Error::denied("only a script that a recording started asks this"))?;
    session.note(ChangeKind::Scripts);
    Ok(may)
}

/// Takes that the caller on `by` looked at everything of the tracks `read.0` of `session` up to `read.1`: the lane says how
/// far an armed script lies behind. Nothing for any other caller.
pub fn read_by<H: TrackHost>(host: &Arc<H>, session: &H::Session, by: Connection, read: (&[TrackRef], SessionTime)) {
    let track = host.tracks().of(session.key());
    if track.armed.runs().is_empty() {
        return;
    }
    if let Ok(me) = host.actors().me(by) {
        let of = track.entry_of(me.id);
        track.armed.of_actor(me.id, of, |script| script.has_read(read.0, read.1));
    }
}

/// Takes that a recording of `session` began for `by`, or that one ended. The recording never waits for it: the scripts
/// start on a task. Told again for a recording that goes on, it does nothing. One that a script began starts none: two
/// could start each other for ever. The caller holds no lock on the tapes.
pub fn recording<H: TrackHost>(host: &Arc<H>, session: &Arc<H::Session>, by: Connection, is_on: bool) {
    let track = host.tracks().of(session.key());
    match recorded(&**session) {
        None => over(host, session, &track),
        // some of its sources stopped, or the next one began already
        Some(_) if !is_on => {}
        Some(run) => begin(host, session, &track, (run, by)),
    }
}

/// The run that `session` records now.
fn recorded<S: ScriptedSession>(session: &S) -> Option<RunId> {
    session.tapes().recording().map(|(at, _)| at.run)
}

fn begin<H: TrackHost>(host: &Arc<H>, session: &Arc<H::Session>, track: &Arc<Track>, (run, by): (RunId, Connection)) {
    let Some(before) = track.armed.begin(run) else { return };
    // those of a recording whose end nobody told
    stop_runs(host, before);
    // read before who it is: a caller that comes in between is another one
    let arrival = host.actors().arrival(by);
    let by = whose(&**host, by).filter(|_| track.off().is_none() && !entries::<H>(session).is_empty());
    let (Some(by), Some(arrival)) = (by, arrival) else {
        return track.armed.stop();
    };
    let began = host.clock().now();
    let work = follow(Arc::downgrade(host), session.key(), (Of { run, by, arrival }, began));
    if let Err(error) = host.tasks().spawn(ARM_TASK, Box::pin(work)) {
        track.armed.stop();
        for entry in entries::<H>(session) {
            track.began(&met(&entry, began), Err(NotStarted::Refused(error.to_string())));
        }
        session.note(ChangeKind::Scripts);
    }
}

/// For whom the scripts of a recording that `by` began start; `None` when a script began it, or that caller left.
fn whose<H: ScriptHost>(host: &H, by: Connection) -> Option<By> {
    let me = host.actors().me(by).ok()?;
    let is_script = host.scripting().runs.starter_of(me.id).is_some();
    (!is_script).then_some(By { connection: by, is_agents: me.kind != ActorKind::Person })
}

/// Stops the scripts of a recording that ended; the `on_end` of each runs.
fn over<H: TrackHost>(host: &Arc<H>, session: &H::Session, track: &Track) {
    let had_scripts = track.armed.has_scripts();
    track.armed.end();
    stop_runs(host, track.armed.runs());
    if had_scripts {
        session.note(ChangeKind::Scripts);
    }
}

fn stop_runs<H: ScriptHost>(host: &Arc<H>, runs: Vec<ScriptRunId>) {
    for run in runs {
        // false for one that ended and was forgotten since
        let _was_there = host.scripting().runs.stop(run);
    }
}

/// The entries of `session` that a recording starts.
fn entries<H: TrackHost>(session: &H::Session) -> Vec<Held> {
    held::<H>(session).into_iter().take(ENTRIES_MAX).filter(is_armed).collect()
}

fn is_armed(entry: &Held) -> bool {
    is_waiter(entry) || (entry.shown.entry.is_on && entry.when.runs == EntryRuns::WhileRecording)
}

/// `entry` as due since the recording began at `began`. Its place only says where it is shown.
fn met(entry: &Held, began: SessionTime) -> Met {
    Met {
        entry: Entry {
            entry: entry.shown.id,
            script: entry.script(),
            place: entry.place.unwrap_or(EntryPlace::Moment(began)),
            when: entry.when,
        },
        planned: began,
        speed: 1,
    }
}

/// How often the entry with `settings` lets its script act in a minute.
pub(crate) fn per_minute(settings: &str) -> Result<Count<Item, u64>, String> {
    if settings.is_empty() {
        return Ok(Count::new(PER_MINUTE));
    }
    let settings: serde_json::Value = serde_json::from_str(settings).map_err(|error| format!("its settings are no JSON: {error}"))?;
    let Some(value) = settings.get(PER_MINUTE_SETTING) else {
        return Ok(Count::new(PER_MINUTE));
    };
    let value = value.as_u64().filter(|value| PER_MINUTE_RANGE.contains(value));
    let value = value.ok_or_else(|| format!("its setting {PER_MINUTE_SETTING} is no whole number from 1 to {PER_MINUTE_MAX}"))?;
    Ok(Count::new(value))
}

/// What the task of a recording still has to start.
struct Pending {
    /// The scripts without a place among the runs.
    places: VecDeque<Met>,
    /// The entries that wait for an item.
    waiters: Waiters,
}

/// Starts the scripts of the recording `of.0` for `of.1`, those without a place as one comes free, until it ended. Those that
/// wait for an item judge all it holds then, and start what is still due.
async fn follow<H: TrackHost>(host: Weak<H>, project: ProjectKey, (of, began): (Of, SessionTime)) {
    let run = of.run;
    let Some(mut pending) = armed(&host, project, (of, began)).await else {
        return;
    };
    loop {
        let Some((host, session)) = open(&host, project) else { return };
        let track = host.tracks().of(project);
        // asked before the look, which then sees the last item of one that ended
        let is_over = recorded(&*session) != Some(run);
        if is_over && track.armed.goes_on(run) {
            over(&host, &session, &track);
        }
        if is_over {
            unstarted(&*session, &track, std::mem::take(&mut pending.places));
        } else {
            start_waiting(&host, &session, &track, of, &mut pending.places).await;
        }
        let is_done = !watch((&host, &session), &track, of, &mut pending.waiters).await;
        if is_over && is_done {
            return;
        }
        look_behind(&*host, &session, &track);
        let next = host.clock().now().raw().saturating_add(LOOK_EVERY.get());
        let time = host.clock().sleep_until(SessionTime::new(Nanos::new(next)));
        let is_behind = pending.waiters.are_behind();
        // neither the app nor a project stays open for this
        drop((host, session, track));
        if !is_behind {
            time.await;
        }
    }
}

/// Has the entries that wait for an item judge what came; false when nothing of that is left to do once the recording ended.
async fn watch<H: TrackHost>((host, session): (&Arc<H>, &Arc<H::Session>), track: &Arc<Track>, of: Of, waiters: &mut Waiters) -> bool {
    if track.off().is_some() && track.armed.watches(of.run) {
        track.armed.stop_watching();
        session.note(ChangeKind::Scripts);
    }
    if !track.armed.watches(of.run) {
        waiters.end::<H>(session, track, "the scripts were stopped, or the next recording began, before it could start");
        return false;
    }
    waiters.keep_armed::<H>(session, track, of.run);
    waiters.look(host, session, track, of).await;
    waiters.are_behind() || waiters.have_due()
}

/// Notes how far each script lies behind what was recorded.
fn look_behind<H: TrackHost>(host: &H, session: &H::Session, track: &Track) {
    let mut is_changed = false;
    for (entry, of, at) in track.armed.reads() {
        let Some(newest) = host.newest(session, of) else { continue };
        let behind = newest.raw().saturating_sub(at.raw()).max(0) / 1_000_000;
        is_changed |= track.armed.lies(entry, Millis::new(u32::try_from(behind).unwrap_or(u32::MAX)));
    }
    if is_changed {
        session.note(ChangeKind::Scripts);
    }
}

/// The app and the session of `project`; `None` once either closed.
fn open<H: TrackHost>(host: &Weak<H>, project: ProjectKey) -> Option<(Arc<H>, Arc<H::Session>)> {
    let host = host.upgrade()?;
    let session = host.session(project.session).filter(|session| session.key() == project)?;
    Some((host, session))
}

/// Arms the entries for the recording `of`, which began at `began`; what is to start of them, by time.
async fn armed<H: TrackHost>(host: &Weak<H>, project: ProjectKey, (of, began): (Of, SessionTime)) -> Option<Pending> {
    let (host, session) = open(host, project)?;
    let track = host.tracks().of(project);
    let (mut scripts, mut places, mut waiters) = (Vec::new(), VecDeque::new(), Waiters::default());
    for entry in entries::<H>(&session) {
        let met = met(&entry, began);
        let id = met.entry.entry;
        let per_minute = match per_minute(&entry.shown.entry.settings) {
            Ok(per_minute) => per_minute,
            Err(why) => {
                track.began(&met, Err(NotStarted::Refused(why)));
                continue;
            }
        };
        if !is_waiter(&entry) {
            scripts.push(Script::new(id, per_minute));
            places.push_back(met);
            continue;
        }
        let is_once = entry.when.passes == EntryPasses::Once;
        match waiters.take((&host, &session), (entry, &met), of).await {
            Ok(()) => {
                // how the recording before went is over
                track.forget_last(id);
                scripts.push(Script::on_item(id, per_minute, is_once));
            }
            Err(why) => track.began(&met, Err(why)),
        }
    }
    track.armed.arm(of.run, scripts);
    session.note(ChangeKind::Scripts);
    Some(Pending { places, waiters })
}

/// Says of those in `waiting` that they never got a place.
fn unstarted<S: ScriptedSession>(session: &S, track: &Track, waiting: VecDeque<Met>) {
    if waiting.is_empty() {
        return;
    }
    for met in waiting {
        let why = "the recording ended before a place among the running scripts was free".to_owned();
        track.began(&met, Err(NotStarted::Refused(why)));
    }
    session.note(ChangeKind::Scripts);
}

/// Starts of `waiting` as many as there are free places among the runs.
async fn start_waiting<H: TrackHost>(host: &Arc<H>, session: &Arc<H::Session>, track: &Arc<Track>, of: Of, waiting: &mut VecDeque<Met>) {
    let run = of.run;
    while host.scripting().runs.running(None).len() < SCRIPT_RUNS_MAX {
        if track.off().is_some() || !track.armed.goes_on(run) {
            // switched off, or stopped: none of them starts in this recording any more
            for met in waiting.drain(..) {
                track.armed.forget(run, met.entry.entry);
            }
            return;
        }
        let Some(met) = waiting.pop_front() else { return };
        let entry = met.entry.entry;
        if !entries::<H>(session).iter().any(|held| held.shown.id == entry) {
            // it was taken out or switched off meanwhile
            track.armed.forget(run, entry);
            continue;
        }
        track.armed.set(run, entry, Place::Starts);
        match start_for(host, session, track, &met, (of.by, Some(of.arrival))).await {
            Ok(started) => began(host, track, (run, &met), started),
            Err(NotStarted::Full) => {
                track.armed.set(run, entry, Place::Waits);
                waiting.push_front(met);
                return;
            }
            Err(why) => {
                track.armed.forget(run, entry);
                track.began(&met, Err(why));
            }
        }
        session.note(ChangeKind::Scripts);
    }
}

/// Notes that `started` is the run of `of.1`; stops it when the recording `of.0` ended while it started.
fn began<H: TrackHost>(host: &Arc<H>, track: &Track, (run, met): (RunId, &Met), started: ScriptRunId) {
    track.began(met, Ok(started));
    let entry = met.entry.entry;
    let Some(of) = host.scripting().runs.of(started) else {
        // it ended, and was forgotten since
        return track.armed.forget(run, entry);
    };
    if !track.armed.set(run, entry, Place::Runs(started, of.actor)) {
        stop_runs(host, vec![started]);
    }
}

#[cfg(test)]
mod tests {
    use super::{PER_MINUTE, PER_MINUTE_MAX, per_minute};
    use ww_si::Count;

    #[test]
    fn the_setting_is_a_whole_number_within_its_range() {
        let of = |settings: &str| per_minute(settings).map(Count::get);
        for unset in ["", "{}", r#"{"above": 3}"#] {
            assert_eq!(of(unset), Ok(PER_MINUTE), "{unset}");
        }
        assert_eq!(of(r#"{"per_minute": 600}"#), Ok(PER_MINUTE_MAX));
        for wrong in ["0", "601", "-1", "1.5", "\"10\"", "null"] {
            assert!(of(&format!(r#"{{"per_minute": {wrong}}}"#)).is_err(), "{wrong}");
        }
        assert!(of("{").is_err());
    }
}
