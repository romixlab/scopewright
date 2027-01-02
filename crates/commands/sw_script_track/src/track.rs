//! What the entries of one project do in this run of the app: whether play starts them, what is due, and how each went
//! last (SCR-13). Nothing of it is saved.

use crate::ahead::{AHEAD_MAX, Ahead, PREPARED_MAX};
use crate::arming::Armed;
use crate::bench_state::Bench;
use crate::check_runs::CheckRuns;
use crate::engine::{Due, Engine, Entry, Left, Met};
use crate::stretch::{Stretches, is_stretch};
use crate::whereabouts::{CameFrom, Rest};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use sw_actors::{Arrived, ProjectKey};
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

    /// Notes that `window` tells how `project` plays: a window plays one project, so it left the others.
    pub(crate) fn told_from(&self, window: Arrived, project: ProjectKey) {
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
    /// The caller the scripts start for, and nobody who gets its connection later.
    pub who: Arrived,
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
    /// Play left the stretch before its script started: nothing is said of it.
    Left,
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
    window: Option<Arrived>,
    off: Option<Off>,
    /// Whether a task follows play.
    is_followed: bool,
    /// Those that found no free place among the runs.
    waiting: VecDeque<Met>,
    last: HashMap<EntryRef, Last>,
    /// Where the runs the entries started came from, oldest first.
    here: VecDeque<(ActorId, CameFrom)>,
    /// Where play came to rest; `None` while it plays, and where nobody saw it rest.
    rest: Option<Rest>,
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
            if state.engine.plays() {
                state.rest = None;
            }
            if !matches!(told, PlayTold::Corrected(_)) {
                state.by = by;
                // a pause leaves no stretch: one that waits starts once play goes on inside
                state.drop_waiting(|met| !is_stretch(&met.entry));
            }
            let starts = state.engine.plays() && !state.is_followed;
            state.is_followed |= starts;
            starts
        };
        self.nudge.nudge();
        starts
    }

    /// Notes where the playhead is at `now`, as play is about to rest; `cursor` is the view's then. Nothing where it rests
    /// already.
    pub(crate) fn rests(&self, now: SessionTime, cursor: Option<SessionTime>) {
        let mut state = locked(&self.state);
        if let Some(at) = state.engine.course().map(|course| course.at(now)) {
            state.rest = Some(Rest { at, cursor });
        }
    }

    /// Takes that nothing plays any more: its task ends.
    fn pause(&self) {
        let follows = self.told(PlayTold::Paused, None);
        debug_assert!(!follows, "a pause starts no task");
    }

    /// The task that was to follow play did not start, or its project or window is gone: play is in no stretch then, and
    /// nobody is left to end one.
    pub(crate) fn unfollowed(&self) {
        {
            let mut state = locked(&self.state);
            state.is_followed = false;
            state.engine.forget();
            state.drop_waiting(|_| true);
        }
        self.stretches.forget();
    }

    /// The window that told last how the timeline plays.
    pub(crate) fn window(&self) -> Option<Arrived> {
        locked(&self.state).window
    }

    /// Whose play it is.
    pub(crate) fn by(&self) -> Option<By> {
        locked(&self.state).by
    }

    /// What of `entries` is due at `now`.
    pub(crate) fn step(&self, entries: &[Entry], now: SessionTime) -> Step {
        // read first: no second lock is taken under this one
        let (ending, is_benched) = (self.stretches.ending(), self.bench.holds());
        let (mut step, ready) = locked(&self.state).step((entries, now), &ending, is_benched);
        self.ahead.keep(&ready);
        // one that is left already, or that never started, has nothing more to end
        step.left.retain(|left| self.stretches.leave(left.entry));
        for met in step.starts.iter().filter(|met| is_stretch(&met.entry)) {
            self.stretches.enter(met);
        }
        step
    }

    /// Whether play is still where `met` starts: false for a stretch it left meanwhile. Asked as its script goes.
    pub fn is_there(&self, met: &Met) -> bool {
        !is_stretch(&met.entry) || !self.stretches.is_left(met.entry.entry)
    }

    /// Notes that the run of the script's actor `actor` begins for `met` at `now`.
    pub fn joined(&self, met: &Met, actor: ActorId, now: SessionTime) {
        let mut state = locked(&self.state);
        while state.here.len() >= RUNS_KEPT_MAX {
            state.here.pop_front();
        }
        let here = CameFrom {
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
        let is_over = is_stretch(&met.entry) && matches!(&how, Err(why) if *why != NotStarted::Full);
        if is_stretch(&met.entry) {
            self.stretches.settle(met, how.as_ref().ok().copied());
        }
        locked(&self.state).began(met, how);
        if is_over {
            // it is left now, and starts when play begins inside again
            self.nudge.nudge();
        }
    }

    /// Forgets how `entry` went last: a new recording has it wait anew.
    pub(crate) fn forget_last(&self, entry: EntryRef) {
        locked(&self.state).last.remove(&entry);
    }

    /// How each entry went last, and how late it started. `status` tells of a run, `None` once it is forgotten.
    pub fn states(
        &self,
        status: impl Fn(ScriptRunId) -> Option<ScriptRunOwned>,
    ) -> HashMap<EntryRef, (ScriptEntryStateOwned, Option<Millis<u32>>)> {
        let ending = self.stretches.ending();
        let mut state = locked(&self.state);
        for last in state.last.values_mut() {
            if let ScriptEntryStateOwned::Running(run) = last.state {
                last.state = status(run).map_or(ScriptEntryStateOwned::Ran(run), |status| ended(run, status));
            }
        }
        let shown = |entry: &EntryRef, last: &Last| match last.state {
            ScriptEntryStateOwned::Running(run) if ending.contains(entry) => ScriptEntryStateOwned::Ending(run),
            _ => last.state.clone(),
        };
        state.last.iter().map(|(entry, last)| (*entry, (shown(entry, last), last.late))).collect()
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

    /// The entry that started the run of `actor`; `None` when none did.
    pub(crate) fn entry_of(&self, actor: ActorId) -> Option<EntryRef> {
        locked(&self.state).came_from(actor).map(|from| from.entry)
    }

    /// Where the run of `actor` came from, and how the timeline plays at `now`, where the view's cursor is `cursor`. `None`
    /// when no entry started it.
    pub fn here(&self, actor: ActorId, now: SessionTime, cursor: Option<SessionTime>) -> Option<EntryHere> {
        let state = locked(&self.state);
        let from = state.came_from(actor)?;
        Some(from.here((state.engine.course(), now), (state.rest, cursor)))
    }

    /// Lets play start the entries, or none of them: then it leaves the stretches it is in.
    pub fn switch(&self, on: bool) {
        {
            let mut state = locked(&self.state);
            state.off = (!on).then_some(Off::Person);
            state.engine.start_over();
            state.drop_waiting(|met| !on || !is_stretch(&met.entry));
            if !on {
                state.engine.leave_all();
            }
        }
        self.nudge.nudge();
    }

    /// Ends what the pieces keep under way for the entries, leaves the stretches play is in, and forgets those that wait
    /// for a free place. The runs themselves are stopped by who calls it.
    pub fn stop_all(&self) {
        {
            let mut state = locked(&self.state);
            state.drop_waiting(|_| true);
            state.engine.leave_all();
        }
        self.ahead.stop();
        self.bench.stop();
        self.checks.stop();
        self.armed.stop();
        self.nudge.nudge();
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
    fn came_from(&self, actor: ActorId) -> Option<&CameFrom> {
        self.here.iter().rev().find(|(of, _)| *of == actor).map(|(_, from)| from)
    }

    /// What of `entries` is due at `now`, and the entries whose script is to stand ready. The runs of `ending` were left and
    /// still go on. While a bench run holds the bench, play starts none.
    fn step(&mut self, (entries, now): (&[Entry], SessionTime), ending: &[EntryRef], is_benched: bool) -> (Step, Vec<EntryRef>) {
        let is_off = is_benched || self.off.is_some();
        // switched off there are none: play leaves those it is in
        let entries: &[Entry] = if is_off { &[] } else { entries };
        if is_benched {
            self.drop_waiting(|_| true);
        }
        let mut due = self.engine.take_due(entries, now);
        let left = std::mem::take(&mut due.left);
        // in a pause the task goes on for the stretches play is in: they may be taken away or stopped
        self.is_followed = self.engine.plays() || !self.engine.is_out();
        let is_changed = due.circling.is_some() || !left.is_empty();
        let starts = self.take(due, |entry| ending.contains(&entry) || left.iter().any(|left| left.entry == entry));
        let mut soon = if is_off {
            Vec::new()
        } else {
            self.engine.coming(entries, now, AHEAD_MAX)
        };
        soon.truncate(PREPARED_MAX);
        // what starts now takes the run that stands ready for it
        let ready = starts.iter().chain(&self.waiting).chain(&soon).map(|met| met.entry.entry).collect();
        let look = now.raw().saturating_add(LOOK_EVERY.get());
        let next = self.engine.next_due(entries).map_or(look, |due| due.raw().min(look));
        let step = Step {
            left,
            soon,
            starts,
            next: self.is_followed.then(|| SessionTime::new(Nanos::new(next))),
            is_changed,
        };
        (step, ready)
    }

    /// What to start of `due` and of what waits. One that `is_held` waits until its last run ended.
    fn take(&mut self, due: Due, is_held: impl Fn(EntryRef) -> bool) -> Vec<Met> {
        // play left it, or came in again meanwhile
        let is_old = |state: &Self, met: &Met| {
            let entry = met.entry.entry;
            is_stretch(&met.entry) && (!state.engine.is_in(entry) || due.starts.iter().any(|start| start.entry.entry == entry))
        };
        let waited: Vec<Met> = self.waiting.drain(..).collect();
        let (old, mut starts): (Vec<Met>, Vec<Met>) = waited.into_iter().partition(|met| is_old(self, met));
        for met in old {
            self.forget_waiting(met.entry.entry);
        }
        if let Some(entry) = due.circling {
            self.off = Some(Off::Circling(entry));
            self.waiting.extend(starts);
            self.drop_waiting(|_| true);
            self.engine.leave_all();
            return self.free(due.starts, is_held);
        }
        starts.extend(due.starts);
        self.free(starts, is_held)
    }

    /// Those of `starts` that may start now; the others wait: until the timeline plays, or while they are held.
    fn free(&mut self, starts: Vec<Met>, is_held: impl Fn(EntryRef) -> bool) -> Vec<Met> {
        let plays = self.engine.plays();
        let (free, held): (Vec<Met>, Vec<Met>) =
            starts.into_iter().partition(|met| plays && !(is_stretch(&met.entry) && is_held(met.entry.entry)));
        self.waiting.extend(held);
        free
    }

    fn began(&mut self, met: &Met, how: Result<ScriptRunId, NotStarted>) {
        let entry = met.entry.entry;
        let late = self.last.get(&entry).and_then(|last| last.late);
        // read before a stretch is left; a pause leaves none, so it waits on
        let may_wait = self.may_wait(&met.entry);
        if is_stretch(&met.entry) && matches!(&how, Err(why) if *why != NotStarted::Full) {
            self.engine.leave(entry);
        }
        match how {
            Ok(run) => self.note(entry, ScriptEntryStateOwned::Running(run), late),
            Err(NotStarted::Full) => self.found_no_place(met, may_wait),
            Err(NotStarted::Foreign | NotStarted::Left) => {
                self.last.remove(&entry);
            }
            Err(NotStarted::Skipped(why)) => self.note(entry, ScriptEntryStateOwned::Skipped(why), None),
            Err(NotStarted::Refused(why)) => self.note(entry, refused(&why), None),
        }
    }

    /// Whether `entry` may wait for a place: a stretch while play is in it, another while the timeline plays.
    fn may_wait(&self, entry: &Entry) -> bool {
        if is_stretch(entry) {
            self.engine.is_in(entry.entry)
        } else {
            self.engine.plays()
        }
    }

    /// `met` finds as many scripts running as may: it waits, or says that it did not start.
    fn found_no_place(&mut self, met: &Met, may_wait: bool) {
        let entry = met.entry.entry;
        if may_wait && self.waiting.len() < ENTRIES_MAX {
            self.waiting.push_back(*met);
            self.note(entry, ScriptEntryStateOwned::Waiting, None);
        } else if is_stretch(&met.entry) {
            self.forget_waiting(entry);
        } else {
            self.note(entry, refused("as many scripts run as may"), None);
        }
    }

    fn note(&mut self, entry: EntryRef, state: ScriptEntryStateOwned, late: Option<Millis<u32>>) {
        self.last.insert(entry, Last { state, late });
    }

    /// Forgets those that wait and that `is_meant` picks.
    fn drop_waiting(&mut self, is_meant: impl Fn(&Met) -> bool) {
        let (gone, stay): (Vec<Met>, Vec<Met>) = self.waiting.drain(..).partition(is_meant);
        self.waiting.extend(stay);
        for met in gone {
            self.forget_waiting(met.entry.entry);
        }
    }

    /// `entry` waits no more. How a run of it that still ends goes stays to be told.
    fn forget_waiting(&mut self, entry: EntryRef) {
        if self.last.get(&entry).is_some_and(|last| last.state == ScriptEntryStateOwned::Waiting) {
            self.last.remove(&entry);
        }
    }
}

fn refused(why: &str) -> ScriptEntryStateOwned {
    let why = why[..why.floor_char_boundary(MESSAGE_MAX)].to_owned();
    ScriptEntryStateOwned::Refused { why: MaxLen::new(why).expect("cut at the limit") }
}

/// How `run` of an entry goes, or went.
pub(crate) fn ended(run: ScriptRunId, status: ScriptRunOwned) -> ScriptEntryStateOwned {
    match status.state {
        ScriptRunStateOwned::Done => ScriptEntryStateOwned::Ran(run),
        ScriptRunStateOwned::Stopped => ScriptEntryStateOwned::Stopped(run),
        ScriptRunStateOwned::Failed { error } => ScriptEntryStateOwned::Failed { run, error },
        _ => ScriptEntryStateOwned::Running(run),
    }
}
