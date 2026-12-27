//! What the entries of one project do in this run of the app: whether play starts them, what is due, and how each went
//! last (SCR-13). Nothing of it is saved.

use crate::ahead::{AHEAD_MAX, Ahead, PREPARED_MAX};
use crate::armed::Armed;
use crate::bench::Bench;
use crate::checks::CheckRuns;
use crate::engine::{Due, Engine, Entry, Left, Met};
use crate::stretch::Stretches;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, ProjectKey};
use sw_api_types::{ActorId, EntryRef, SessionId, SessionTime};
use sw_script_api::{
    ENTRIES_MAX, EntriesSwitch, EntryHere, EntrySkipped, MESSAGE_MAX, RUNS_KEPT_MAX, ScriptEntryStateOwned, ScriptRunId, ScriptRunOwned,
    ScriptRunStateOwned,
};
use sw_session_host::lock::locked;
use sw_session_host::nudge::Nudge;
use sw_view_api::PlayTold;
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// The longest wait of the task that follows play: an entry put or moved meanwhile is met, and one that found no free
/// place among the runs is tried again.
pub(crate) const LOOK_EVERY: Nanos<i64> = Nanos::new(100_000_000);

/// The entries' state of every open project.
#[derive(Default)]
pub struct Tracks(Mutex<HashMap<ProjectKey, Arc<Track>>>);

impl Tracks {
    /// That of `project`.
    pub fn of(&self, project: ProjectKey) -> Arc<Track> {
        Arc::clone(locked(&self.0).entry(project).or_default())
    }

    /// Notes that the window on `window` tells how `project` plays: a window plays one project, so it left the others.
    pub(crate) fn told_from(&self, window: Connection, project: ProjectKey) {
        let left: Vec<_> = {
            let tracks = locked(&self.0);
            let others = tracks.iter().filter(|(of, track)| **of != project && track.window() == Some(window));
            others.map(|(_, track)| Arc::clone(track)).collect()
        };
        for track in left {
            track.pause();
        }
        locked(&self.of(project).state).window = Some(window);
    }

    /// Forgets the projects of session `id`, which closed.
    pub fn forget(&self, id: SessionId) {
        let gone: Vec<_> = locked(&self.0).extract_if(|project, _| project.session == id).collect();
        for (_, track) in gone {
            track.pause();
            track.stop_all();
        }
    }
}

/// Whose play it is: the entries it meets start for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct By {
    /// The connection the scripts start for.
    pub connection: Connection,
    /// An agent asked for it: its own permissions decide, and no agreement of the person's counts.
    pub is_agents: bool,
}

/// Why an entry that was due did not start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotStarted {
    /// As many scripts run as may; it is tried again while the timeline plays.
    Full,
    /// It came with the project and the person agreed to nothing yet: nothing is said of it.
    Foreign,
    /// Play meets it and does not start it.
    Skipped(EntrySkipped),
    /// Another reason, for the person.
    Refused(String),
}

/// Why no entry starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Off {
    Person,
    Circling(EntryRef),
}

/// How an entry went last.
#[derive(Clone, Debug)]
struct Last {
    state: ScriptEntryStateOwned,
    late: Option<Millis<u32>>,
}

/// The entries of one project.
#[derive(Default)]
pub struct Track {
    state: Mutex<State>,
    /// Wakes the task that follows play.
    pub(crate) nudge: Nudge,
    /// The runs that stand ready for what comes next.
    pub(crate) ahead: Ahead,
    /// The stretches play is in.
    pub(crate) stretches: Stretches,
    pub(crate) bench: Bench,
    pub(crate) checks: CheckRuns,
    /// The scripts a recording started.
    pub(crate) armed: Armed,
}

#[derive(Default)]
struct State {
    engine: Engine,
    by: Option<By>,
    /// The window that told last how the timeline plays.
    window: Option<Connection>,
    off: Option<Off>,
    /// Whether a task follows play.
    is_followed: bool,
    /// Those that found no free place among the runs.
    waiting: VecDeque<Met>,
    last: HashMap<EntryRef, Last>,
    /// Where the runs the entries started came from, oldest first.
    here: VecDeque<(ActorId, EntryHere)>,
}

/// What the task that follows play does next.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// Leave these first: play is out of them.
    pub left: Vec<Left>,
    /// Make these ready: they are due soon, the next first.
    pub soon: Vec<Met>,
    /// Start these.
    pub starts: Vec<Met>,
    /// Look again then; `None` ends the task.
    pub next: Option<SessionTime>,
    /// Whether how an entry went changed.
    pub is_changed: bool,
}

impl Track {
    /// Takes how the timeline plays, and for whom. True when a task is to follow it from now on.
    #[must_use = "without a task that follows it nothing starts"]
    pub fn told(&self, told: PlayTold, by: Option<By>) -> bool {
        let starts = {
            let mut state = locked(&self.state);
            state.engine.told(told);
            if !matches!(told, PlayTold::Corrected(_)) {
                state.by = by;
                state.drop_waiting();
            }
            let starts = state.engine.plays() && !state.is_followed;
            state.is_followed |= starts;
            starts
        };
        self.nudge.nudge();
        starts
    }

    /// Takes that nothing plays any more: its task ends.
    fn pause(&self) {
        let follows = self.told(PlayTold::Paused, None);
        debug_assert!(!follows, "a pause starts no task");
    }

    /// The task that was to follow play did not start.
    pub(crate) fn unfollowed(&self) {
        locked(&self.state).is_followed = false;
    }

    /// The window that told last how the timeline plays.
    pub(crate) fn window(&self) -> Option<Connection> {
        locked(&self.state).window
    }

    /// Whose play it is.
    pub(crate) fn by(&self) -> Option<By> {
        locked(&self.state).by
    }

    /// What of `entries` is due at `now`.
    pub(crate) fn step(&self, entries: &[Entry], now: SessionTime) -> Step {
        let mut state = locked(&self.state);
        if !state.engine.plays() {
            state.is_followed = false;
            return Step::default();
        }
        let mut due = state.engine.take_due(entries, now);
        let left = std::mem::take(&mut due.left);
        let (starts, is_changed) = if state.off.is_some() {
            (Vec::new(), false)
        } else {
            state.take(due)
        };
        let mut soon = if state.off.is_some() {
            Vec::new()
        } else {
            state.engine.coming(entries, now, AHEAD_MAX)
        };
        soon.truncate(PREPARED_MAX);
        self.ahead.keep(&soon.iter().map(|met| met.entry.entry).collect::<Vec<_>>());
        let look = now.raw().saturating_add(LOOK_EVERY.get());
        let next = state.engine.next_due(entries).map_or(look, |due| due.raw().min(look));
        Step {
            left,
            soon,
            starts,
            next: Some(SessionTime::new(Nanos::new(next))),
            is_changed,
        }
    }

    /// Notes that the run of the script's actor `actor` begins for `met` at `now`.
    pub fn joined(&self, met: &Met, actor: ActorId, now: SessionTime) {
        let mut state = locked(&self.state);
        while state.here.len() >= RUNS_KEPT_MAX {
            state.here.pop_front();
        }
        let here = EntryHere {
            entry: met.entry.entry,
            place: met.entry.place,
            planned: met.planned,
            started: now,
            speed: met.speed,
        };
        state.here.push_back((actor, here));
        let late = now.raw().saturating_sub(met.planned.raw()).max(0) / 1_000_000;
        state.note(
            met.entry.entry,
            ScriptEntryStateOwned::Waiting,
            Some(Millis::new(u32::try_from(late).unwrap_or(u32::MAX))),
        );
    }

    /// Notes how the start of `met` went.
    pub fn began(&self, met: &Met, how: Result<ScriptRunId, NotStarted>) {
        let entry = met.entry.entry;
        let mut state = locked(&self.state);
        let late = state.last.get(&entry).and_then(|last| last.late);
        match how {
            Ok(run) => state.note(entry, ScriptEntryStateOwned::Running(run), late),
            Err(NotStarted::Full) if state.engine.plays() && state.waiting.len() < ENTRIES_MAX => {
                state.waiting.push_back(*met);
                state.note(entry, ScriptEntryStateOwned::Waiting, None);
            }
            Err(NotStarted::Full) => state.note(entry, refused("as many scripts run as may"), None),
            Err(NotStarted::Foreign) => {
                state.last.remove(&entry);
            }
            Err(NotStarted::Skipped(why)) => state.note(entry, ScriptEntryStateOwned::Skipped(why), None),
            Err(NotStarted::Refused(why)) => state.note(entry, refused(&why), None),
        }
    }

    /// How each entry went last, and how late it started. `status` tells of a run, `None` once it is forgotten.
    pub fn states(
        &self,
        status: impl Fn(ScriptRunId) -> Option<ScriptRunOwned>,
    ) -> HashMap<EntryRef, (ScriptEntryStateOwned, Option<Millis<u32>>)> {
        let mut state = locked(&self.state);
        for last in state.last.values_mut() {
            if let ScriptEntryStateOwned::Running(run) = last.state {
                last.state = status(run).map_or(ScriptEntryStateOwned::Ran(run), |status| ended(run, status));
            }
        }
        state.last.iter().map(|(entry, last)| (*entry, (last.state.clone(), last.late))).collect()
    }

    /// The runs the entries started, those that ended too.
    pub fn runs(&self) -> Vec<ScriptRunId> {
        let state = locked(&self.state);
        let run = |last: &Last| match last.state {
            ScriptEntryStateOwned::Running(run) => Some(run),
            _ => None,
        };
        state.last.values().filter_map(run).collect()
    }

    /// Where the run of `actor` came from; `None` when no entry started it.
    pub fn here(&self, actor: ActorId) -> Option<EntryHere> {
        locked(&self.state).here.iter().rev().find(|(of, _)| *of == actor).map(|(_, here)| *here)
    }

    /// Lets play start the entries, or none of them.
    pub fn switch(&self, on: bool) {
        let mut state = locked(&self.state);
        state.off = (!on).then_some(Off::Person);
        state.engine.start_over();
        state.drop_waiting();
    }

    /// Ends what the pieces keep under way for the entries, and forgets those that wait for a free place. The runs
    /// themselves are stopped by who calls it.
    pub fn stop_all(&self) {
        locked(&self.state).drop_waiting();
        self.ahead.stop();
        self.stretches.stop();
        self.bench.stop();
        self.checks.stop();
        self.armed.stop();
    }

    /// Why play starts no entry; `None` while it does.
    pub fn off(&self) -> Option<EntriesSwitch> {
        locked(&self.state).off.map(|off| match off {
            Off::Person => EntriesSwitch::Off,
            Off::Circling(entry) => EntriesSwitch::Circling { entry },
        })
    }
}

impl State {
    /// What to start of `due` and of what waits, and whether it changed how an entry went.
    fn take(&mut self, due: Due) -> (Vec<Met>, bool) {
        for (entry, why) in &due.skipped {
            self.note(*entry, ScriptEntryStateOwned::Skipped(*why), None);
        }
        if let Some(entry) = due.circling {
            self.off = Some(Off::Circling(entry));
            self.drop_waiting();
            return (due.starts, true);
        }
        let is_changed = !due.skipped.is_empty();
        let starts = self.waiting.drain(..).chain(due.starts).collect();
        (starts, is_changed)
    }

    fn note(&mut self, entry: EntryRef, state: ScriptEntryStateOwned, late: Option<Millis<u32>>) {
        self.last.insert(entry, Last { state, late });
    }

    fn drop_waiting(&mut self) {
        for met in self.waiting.drain(..) {
            self.last.remove(&met.entry.entry);
        }
    }
}

fn refused(why: &str) -> ScriptEntryStateOwned {
    let why = why[..why.floor_char_boundary(MESSAGE_MAX)].to_owned();
    ScriptEntryStateOwned::Refused { why: MaxLen::new(why).expect("cut at the limit") }
}

/// How `run` of an entry goes, or went.
fn ended(run: ScriptRunId, status: ScriptRunOwned) -> ScriptEntryStateOwned {
    match status.state {
        ScriptRunStateOwned::Done => ScriptEntryStateOwned::Ran(run),
        ScriptRunStateOwned::Stopped => ScriptEntryStateOwned::Stopped(run),
        ScriptRunStateOwned::Failed { error } => ScriptEntryStateOwned::Failed { run, error },
        _ => ScriptEntryStateOwned::Running(run),
    }
}
