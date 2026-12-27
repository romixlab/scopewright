//! Entries armed for a recording (SCR-13): their scripts start with it, wait for what they look for, and end with it.
//!
//! The recording tells only that it began or ended ([recording]). One task per recording starts the scripts and tries
//! those again that found no free place among the runs. It also looks whether the recording still runs, so an end that
//! nobody told stops the scripts too.

use crate::area::{EntriesArea, Reply};
use crate::engine::{Entry, Met};
use crate::list::{Held, held};
use crate::stage::{TrackHost, start_for};
use crate::track::{By, NotStarted, Track};
use core::ops::RangeInclusive;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};
use sw_actors::{Connection, ProjectKey};
use sw_api_types::{ActorId, ActorKind, EntryRef, RunId, SessionTime, TrackRef};
use sw_script_api::{ENTRIES_MAX, EntryPlace, EntryRuns, SCRIPT_RUNS_MAX, ScriptEntryStateOwned, ScriptRunId};
use sw_scripts::{ScriptHost, ScriptedSession};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// The name of the task that starts the scripts of a recording.
const ARM_TASK: &str = "sw-script-armed";
/// How often that task looks for a free place, and whether the recording still runs.
const LOOK_EVERY: Nanos<i64> = Nanos::new(100_000_000);
/// The time the firings of a script are counted in.
const MINUTE: Nanos<i64> = Nanos::new(60_000_000_000);
/// How often a script may act in a minute when its entry does not say.
const PER_MINUTE: u64 = 10;
/// How often an entry may let its script act in a minute.
const PER_MINUTE_MAX: u64 = 600;
/// What an entry may say of that.
const PER_MINUTE_RANGE: RangeInclusive<u64> = 1..=PER_MINUTE_MAX;
/// The name of that setting.
const PER_MINUTE_SETTING: &str = "per_minute";

/// The scripts of a project that a recording started.
#[derive(Debug, Default)]
pub(crate) struct Armed(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    /// The recording the scripts are of, the last one once it ended.
    recording: Option<RunId>,
    /// Whether the scripts of that recording are over: it ended, somebody stopped them, or it starts none.
    is_over: bool,
    /// Those of the last recording: one that was stopped still runs its `on_end`.
    scripts: Vec<Script>,
}

/// The script of an entry in one recording.
#[derive(Debug)]
struct Script {
    entry: EntryRef,
    place: Place,
    /// How often it may act in a minute.
    per_minute: Count<Item, u64>,
    fired: Count<Item, u32>,
    left_out: Count<Item, u32>,
    /// When it acted within the last [MINUTE], oldest first; at most [PER_MINUTE_MAX].
    lately: VecDeque<SessionTime>,
    /// Up to where it read which track last.
    read: Option<(TrackRef, SessionTime)>,
    /// How far that lies behind the newest item of the track, as the task found it last.
    behind: Millis<u32>,
}

/// Where a script is on its way to a place among the runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// As many scripts run as may.
    Waits,
    Starts,
    Runs(ScriptRunId, ActorId),
}

impl Script {
    fn new(entry: EntryRef, per_minute: Count<Item, u64>) -> Self {
        Self {
            entry,
            place: Place::Waits,
            per_minute,
            fired: Count::new(0),
            left_out: Count::new(0),
            lately: VecDeque::new(),
            read: None,
            behind: Millis::new(0),
        }
    }

    /// Whether it may act at `now`; counts it either way.
    fn fire(&mut self, now: SessionTime) -> bool {
        let is_old = |at: &SessionTime| now.raw().saturating_sub(at.raw()) >= MINUTE.get();
        while self.lately.front().is_some_and(is_old) {
            self.lately.pop_front();
        }
        let may = (self.lately.len() as u64) < self.per_minute.get();
        let counted = if may {
            self.lately.push_back(now);
            &mut self.fired
        } else {
            &mut self.left_out
        };
        *counted = Count::new(counted.get().saturating_add(1));
        may
    }

    /// Notes that it looked at everything of `tracks` up to `at`.
    fn has_read(&mut self, tracks: &[TrackRef], at: SessionTime) {
        let same = self.read.filter(|(track, _)| tracks.contains(track));
        self.read = match same {
            Some((track, was)) => Some((track, was.max(at))),
            None => tracks.first().map(|track| (*track, at)).or(self.read),
        };
    }
}

impl State {
    fn runs(&self) -> Vec<ScriptRunId> {
        let run = |script: &Script| match script.place {
            Place::Runs(run, _) => Some(run),
            Place::Waits | Place::Starts => None,
        };
        self.scripts.iter().filter_map(run).collect()
    }
}

impl Armed {
    /// Takes that `run` records, and gives the runs of the recording before it; `None` when it was told before.
    fn begin(&self, run: RunId) -> Option<Vec<ScriptRunId>> {
        let mut state = locked(&self.0);
        if state.recording == Some(run) {
            return None;
        }
        let before = std::mem::take(&mut *state);
        state.recording = Some(run);
        Some(before.runs())
    }

    /// The runs that go on, or went on until they ended.
    fn runs(&self) -> Vec<ScriptRunId> {
        locked(&self.0).runs()
    }

    /// Whether the last recording has scripts: those that wait, run or ran.
    fn has_scripts(&self) -> bool {
        !locked(&self.0).scripts.is_empty()
    }

    /// Starts no more of them, and forgets those that wait: the runs were stopped, or are by who calls it.
    pub(crate) fn stop(&self) {
        let mut state = locked(&self.0);
        state.is_over = true;
        state.scripts.retain(|script| script.place != Place::Waits);
    }

    /// Whether the scripts of the recording `run` go on.
    fn goes_on(&self, run: RunId) -> bool {
        let state = locked(&self.0);
        state.recording == Some(run) && !state.is_over
    }

    /// Takes the entries that the recording `run` arms.
    fn arm(&self, run: RunId, scripts: Vec<Script>) {
        let mut state = locked(&self.0);
        if state.recording == Some(run) && !state.is_over {
            state.scripts = scripts;
        }
    }

    /// Notes where the script of `entry` is now. False when the recording `run` is over: it is not to run then.
    fn set(&self, run: RunId, entry: EntryRef, place: Place) -> bool {
        let mut state = locked(&self.0);
        if state.recording != Some(run) {
            return false;
        }
        if let Some(script) = state.scripts.iter_mut().find(|script| script.entry == entry) {
            script.place = place;
        }
        !state.is_over
    }

    /// Forgets the script of `entry`, which does not start.
    fn forget(&self, run: RunId, entry: EntryRef) {
        let mut state = locked(&self.0);
        if state.recording == Some(run) {
            state.scripts.retain(|script| script.entry != entry);
        }
    }

    /// Runs `with` on the script that acts as `actor`. `of` is the entry whose run that actor is: a script may call before
    /// its start was noted. `None` when no recording started it.
    fn of_actor<T>(&self, actor: ActorId, of: Option<EntryRef>, with: impl FnOnce(&mut Script) -> T) -> Option<T> {
        let is_its = |script: &&mut Script| match script.place {
            Place::Runs(_, runs) => runs == actor,
            Place::Starts => of == Some(script.entry),
            Place::Waits => false,
        };
        locked(&self.0).scripts.iter_mut().find(is_its).map(with)
    }

    /// Up to where the script of each entry read which track last.
    fn reads(&self) -> Vec<(EntryRef, TrackRef, SessionTime)> {
        let read = |script: &Script| script.read.map(|(track, at)| (script.entry, track, at));
        locked(&self.0).scripts.iter().filter_map(read).collect()
    }

    /// Notes that the script of `entry` lies `behind`; true when that changed.
    fn lies(&self, entry: EntryRef, behind: Millis<u32>) -> bool {
        let mut state = locked(&self.0);
        let Some(script) = state.scripts.iter_mut().find(|script| script.entry == entry) else {
            return false;
        };
        std::mem::replace(&mut script.behind, behind) != behind
    }

    /// How the entry `entry` goes, whose last run is as `state` says: while a recording has its script wait, as armed.
    pub(crate) fn shown(&self, entry: EntryRef, state: ScriptEntryStateOwned) -> ScriptEntryStateOwned {
        let armed = locked(&self.0);
        let Some(script) = armed.scripts.iter().find(|script| script.entry == entry) else {
            return state;
        };
        match (script.place, &state) {
            (Place::Waits, _) => ScriptEntryStateOwned::Waiting,
            (Place::Runs(run, _), ScriptEntryStateOwned::Running(now)) if run == *now => ScriptEntryStateOwned::Armed {
                fired: script.fired,
                left_out: script.left_out,
                behind: script.behind,
            },
            _ => state,
        }
    }
}

/// Whether the script of the caller may act on what it found now: at most as often in a minute as its entry says.
pub(crate) fn fire<H: TrackHost>(area: &EntriesArea<'_, H>, cx: &CallContext) -> Reply<bool> {
    let session = area.host.session_of(cx)?;
    let me = area.host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    let track = area.host.tracks().of(session.key());
    let (of, now) = (track.here(me.id).map(|here| here.entry), area.host.clock().now());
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
        let of = track.here(me.id).map(|here| here.entry);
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
    let by = whose(&**host, by).filter(|_| track.off().is_none() && !entries::<H>(session).is_empty());
    let Some(by) = by else { return track.armed.stop() };
    let began = host.clock().now();
    let work = follow(Arc::downgrade(host), session.key(), (run, by, began));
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
    track.armed.stop();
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
    entry.shown.entry.is_on && entry.when.runs == EntryRuns::WhileRecording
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
fn per_minute(settings: &str) -> Result<Count<Item, u64>, String> {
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

/// Starts the scripts of the recording `of.0` for `of.1`, those without a place as one comes free, until it ended.
async fn follow<H: TrackHost>(host: Weak<H>, project: ProjectKey, (run, by, began): (RunId, By, SessionTime)) {
    let Some(mut waiting) = armed(&host, project, (run, began)) else {
        return;
    };
    loop {
        let Some((host, session)) = open(&host, project) else { return };
        let track = host.tracks().of(project);
        if recorded(&*session) != Some(run) {
            if track.armed.goes_on(run) {
                over(&host, &session, &track);
            }
            return unstarted(&*session, &track, waiting);
        }
        start_waiting(&host, &session, &track, (run, by), &mut waiting).await;
        look_behind(&*host, &session, &track);
        let next = host.clock().now().raw().saturating_add(LOOK_EVERY.get());
        let time = host.clock().sleep_until(SessionTime::new(Nanos::new(next)));
        // neither the app nor a project stays open for this
        drop((host, session, track));
        time.await;
    }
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

/// Arms the entries for the recording `of.0`, which began at `of.1`; those to start, by time.
fn armed<H: TrackHost>(host: &Weak<H>, project: ProjectKey, (run, began): (RunId, SessionTime)) -> Option<VecDeque<Met>> {
    let (host, session) = open(host, project)?;
    let track = host.tracks().of(project);
    let (mut scripts, mut waiting) = (Vec::new(), VecDeque::new());
    for entry in entries::<H>(&session) {
        let met = met(&entry, began);
        match per_minute(&entry.shown.entry.settings) {
            Ok(per_minute) => {
                scripts.push(Script::new(met.entry.entry, per_minute));
                waiting.push_back(met);
            }
            Err(why) => track.began(&met, Err(NotStarted::Refused(why))),
        }
    }
    track.armed.arm(run, scripts);
    session.note(ChangeKind::Scripts);
    Some(waiting)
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
async fn start_waiting<H: TrackHost>(
    host: &Arc<H>,
    session: &Arc<H::Session>,
    track: &Arc<Track>,
    (run, by): (RunId, By),
    waiting: &mut VecDeque<Met>,
) {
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
        match start_for(host, session, track, &met, by).await {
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
    use super::{Armed, PER_MINUTE, PER_MINUTE_MAX, Place, Script, per_minute};
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_api_types::{ActorId, EntryRef, RunId, SessionTime, TrackId, TrackRef};
    use sw_script_api::{ScriptEntryStateOwned, ScriptRunId};
    use ww_si::{Count, Nanos};

    const SECOND: i64 = 1_000_000_000;

    fn time(seconds: i64) -> SessionTime {
        SessionTime::new(Nanos::new(seconds * SECOND))
    }

    fn id(ordinal: u64) -> EntryRef {
        EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal })
    }

    fn recording(nonce: u64) -> RunId {
        RunId { record: [1; 16], nonce }
    }

    fn track(number: u64) -> TrackRef {
        TrackRef { run: recording(1), track: TrackId(number) }
    }

    #[test]
    fn a_script_acts_as_often_in_any_minute_as_its_entry_says() {
        let mut script = Script::new(id(1), Count::new(2));
        let acts: Vec<bool> = [0, 30, 59, 60, 61, 90].into_iter().map(|at| script.fire(time(at))).collect();
        assert_eq!(acts, [true, true, false, true, false, true], "a no does not count as acting");
        assert_eq!((script.fired.get(), script.left_out.get()), (4, 2));
    }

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

    #[test]
    fn a_script_is_as_far_as_the_latest_it_read_of_a_track() {
        let mut script = Script::new(id(1), Count::new(1));
        script.has_read(&[track(1)], time(5));
        script.has_read(&[track(2), track(1)], time(3));
        assert_eq!(script.read, Some((track(1), time(5))), "a late item takes it not back");
        script.has_read(&[track(2)], time(3));
        assert_eq!(script.read, Some((track(2), time(3))), "another track counts for itself");
    }

    #[test]
    fn a_recording_arms_once_and_starts_none_after_a_stop() {
        let armed = Armed::default();
        let (first, second) = (recording(1), recording(2));
        assert_eq!(armed.begin(first), Some(Vec::new()));
        armed.arm(first, vec![Script::new(id(1), Count::new(1)), Script::new(id(2), Count::new(1))]);
        assert!(armed.set(first, id(1), Place::Starts));
        armed.stop();
        assert!(!armed.set(first, id(1), Place::Starts), "it is stopped once it started");
        let idle = ScriptEntryStateOwned::Idle;
        assert_eq!(armed.shown(id(2), idle.clone()), idle, "one that waited is forgotten");
        assert_eq!(armed.begin(first), None, "another source of the same recording arms nothing again");
        let run = Place::Runs(ScriptRunId(7), ActorId(3));
        armed.set(first, id(1), run);
        assert_eq!(armed.begin(second), Some(vec![ScriptRunId(7)]), "what is left of the one before is to stop");
        assert!(armed.goes_on(second), "the new one starts its own");
        assert!(!armed.goes_on(first), "the one before starts no more");
    }
}
