//! The scripts of a project that a recording started: where each is, how often it acted and how far it read. Nothing here
//! starts one: [crate::armed] does.

use std::collections::VecDeque;
use std::sync::Mutex;
use sw_api_types::{ActorId, EntryRef, RunId, SessionTime, TrackRef};
use sw_script_api::{MESSAGE_MAX, ScriptEntryStateOwned, ScriptRunId};
use sw_session_host::lock::locked;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// The time the firings of a script are counted in.
const MINUTE: Nanos<i64> = Nanos::new(60_000_000_000);
/// How often an entry may let its script act in a minute.
pub(crate) const PER_MINUTE_MAX: u64 = 600;

/// The scripts of a project that a recording started.
#[derive(Debug, Default)]
pub(crate) struct Armed(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    /// The recording the scripts are of, the last one once it ended.
    recording: Option<RunId>,
    /// Whether the scripts of that recording are over: it ended, somebody stopped them, or it starts none.
    is_over: bool,
    /// Whether somebody stopped them: nothing starts for an item that is judged later.
    is_stopped: bool,
    /// Those of the last recording: one that was stopped still runs its `on_end`.
    scripts: Vec<Script>,
}

/// The script of an entry in one recording.
#[derive(Debug)]
pub(crate) struct Script {
    pub(crate) entry: EntryRef,
    pub(crate) place: Place,
    /// How often it may act in a minute.
    pub(crate) per_minute: Count<Item, u64>,
    pub(crate) fired: Count<Item, u32>,
    pub(crate) left_out: Count<Item, u32>,
    /// When it acted within the last [MINUTE], oldest first; at most [PER_MINUTE_MAX].
    pub(crate) lately: VecDeque<SessionTime>,
    /// Up to where it read which track last.
    pub(crate) read: Option<(TrackRef, SessionTime)>,
    /// How far that lies behind the newest item of the track, as the task found it last.
    pub(crate) behind: Millis<u32>,
    /// It starts its script once at most in the recording.
    pub(crate) is_once: bool,
    /// How many items were gone before it judged them.
    pub(crate) missed: Count<Item, u64>,
    /// Why it judges nothing now, or not all.
    pub(crate) trouble: Option<String>,
}

/// Where a script is on its way to a place among the runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// As many scripts run as may.
    Waits,
    Starts,
    Runs(ScriptRunId, ActorId),
    /// It starts once an item matches, and runs to its end then.
    Watches,
}

impl Script {
    pub(crate) fn new(entry: EntryRef, per_minute: Count<Item, u64>) -> Self {
        Self {
            entry,
            place: Place::Waits,
            per_minute,
            fired: Count::new(0),
            left_out: Count::new(0),
            lately: VecDeque::new(),
            read: None,
            behind: Millis::new(0),
            is_once: false,
            missed: Count::new(0),
            trouble: None,
        }
    }

    /// The script of `entry` that an item starts: once in the recording when it `is_once`.
    pub(crate) fn on_item(entry: EntryRef, per_minute: Count<Item, u64>, is_once: bool) -> Self {
        Self { place: Place::Watches, is_once, ..Self::new(entry, per_minute) }
    }

    /// Whether it may start for the item at `at` that matches, while it `has_room` for one more; counts it either way.
    pub(crate) fn matched(&mut self, at: SessionTime, has_room: bool) -> bool {
        let is_spent = self.is_once && self.fired.get() > 0;
        if has_room && !is_spent {
            return self.fire(at);
        }
        self.left_out = Count::new(self.left_out.get().saturating_add(1));
        false
    }

    /// Whether it may act at `now`; counts it either way.
    pub(crate) fn fire(&mut self, now: SessionTime) -> bool {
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

    /// How it goes, or went, while `is_on` says whether the recording goes on.
    fn watching(&self, is_on: bool) -> ScriptEntryStateOwned {
        let cut = |why: &String| why[..why.floor_char_boundary(MESSAGE_MAX)].to_owned();
        ScriptEntryStateOwned::Watching {
            is_on,
            fired: self.fired,
            left_out: self.left_out,
            behind: self.behind,
            missed: self.missed,
            trouble: self.trouble.as_ref().map(|why| MaxLen::new(cut(why)).expect("cut at the limit")),
        }
    }

    /// Notes that it looked at everything of `tracks` up to `at`.
    pub(crate) fn has_read(&mut self, tracks: &[TrackRef], at: SessionTime) {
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
            // what an item started ends by itself
            Place::Waits | Place::Starts | Place::Watches => None,
        };
        self.scripts.iter().filter_map(run).collect()
    }
}

impl Armed {
    /// Takes that `run` records, and gives the runs of the recording before it; `None` when it was told before.
    pub(crate) fn begin(&self, run: RunId) -> Option<Vec<ScriptRunId>> {
        let mut state = locked(&self.0);
        if state.recording == Some(run) {
            return None;
        }
        let before = std::mem::take(&mut *state);
        state.recording = Some(run);
        Some(before.runs())
    }

    /// The runs that go on, or went on until they ended.
    pub(crate) fn runs(&self) -> Vec<ScriptRunId> {
        locked(&self.0).runs()
    }

    /// Whether the last recording has scripts: those that wait, run or ran.
    pub(crate) fn has_scripts(&self) -> bool {
        !locked(&self.0).scripts.is_empty()
    }

    /// Starts no more of them, and forgets those that wait: the runs were stopped, or are by who calls it.
    pub(crate) fn stop(&self) {
        self.end();
        self.stop_watching();
    }

    /// Has none of them start for an item any more; the others go on.
    pub(crate) fn stop_watching(&self) {
        locked(&self.0).is_stopped = true;
    }

    /// As [Self::stop], as the recording ended: those that wait for an item judge what it still holds.
    pub(crate) fn end(&self) {
        let mut state = locked(&self.0);
        state.is_over = true;
        state.scripts.retain(|script| script.place != Place::Waits);
    }

    /// Whether the scripts of the recording `run` go on.
    pub(crate) fn goes_on(&self, run: RunId) -> bool {
        let state = locked(&self.0);
        state.recording == Some(run) && !state.is_over
    }

    /// Whether those that wait for an item of the recording `run` may still start their scripts.
    pub(crate) fn watches(&self, run: RunId) -> bool {
        let state = locked(&self.0);
        state.recording == Some(run) && !state.is_stopped
    }

    /// Takes the entries that the recording `run` arms.
    pub(crate) fn arm(&self, run: RunId, scripts: Vec<Script>) {
        let mut state = locked(&self.0);
        if state.recording == Some(run) && !state.is_over {
            state.scripts = scripts;
        }
    }

    /// Notes where the script of `entry` is now. False when the recording `run` is over: it is not to run then.
    pub(crate) fn set(&self, run: RunId, entry: EntryRef, place: Place) -> bool {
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
    pub(crate) fn forget(&self, run: RunId, entry: EntryRef) {
        let mut state = locked(&self.0);
        if state.recording == Some(run) {
            state.scripts.retain(|script| script.entry != entry);
        }
    }

    /// Runs `with` on the script that acts as `actor`. `of` is the entry whose run that actor is: a script may call before
    /// its start was noted. `None` when no recording started it.
    pub(crate) fn of_actor<T>(&self, actor: ActorId, of: Option<EntryRef>, with: impl FnOnce(&mut Script) -> T) -> Option<T> {
        let is_its = |script: &&mut Script| match script.place {
            Place::Runs(_, runs) => runs == actor,
            Place::Starts => of == Some(script.entry),
            Place::Waits | Place::Watches => false,
        };
        locked(&self.0).scripts.iter_mut().find(is_its).map(with)
    }

    /// Runs `with` on the script of `entry` in the recording `run`; `None` once another one began, or it is forgotten.
    pub(crate) fn of_entry<T>(&self, run: RunId, entry: EntryRef, with: impl FnOnce(&mut Script) -> T) -> Option<T> {
        let mut state = locked(&self.0);
        let scripts = (state.recording == Some(run)).then_some(&mut state.scripts)?;
        scripts.iter_mut().find(|script| script.entry == entry).map(with)
    }

    /// Up to where the script of each entry read which track last.
    pub(crate) fn reads(&self) -> Vec<(EntryRef, TrackRef, SessionTime)> {
        let read = |script: &Script| script.read.map(|(track, at)| (script.entry, track, at));
        locked(&self.0).scripts.iter().filter_map(read).collect()
    }

    /// Notes that the script of `entry` lies `behind`; true when that changed.
    pub(crate) fn lies(&self, entry: EntryRef, behind: Millis<u32>) -> bool {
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
            // what its script failed with comes first
            (
                Place::Watches,
                ScriptEntryStateOwned::Failed { .. } | ScriptEntryStateOwned::Refused { .. } | ScriptEntryStateOwned::Skipped(_),
            ) => state,
            (Place::Watches, _) => script.watching(!armed.is_over && !armed.is_stopped),
            (Place::Runs(run, _), ScriptEntryStateOwned::Running(now)) if run == *now => ScriptEntryStateOwned::Armed {
                fired: script.fired,
                left_out: script.left_out,
                behind: script.behind,
            },
            _ => state,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Armed, Place, Script};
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
    fn an_entry_that_acts_once_counts_what_matches_later() {
        let mut script = Script::on_item(id(1), Count::new(600), true);
        let acts: Vec<bool> = [0, 1, 200].into_iter().map(|at| script.matched(time(at), true)).collect();
        assert_eq!(acts, [true, false, false]);
        assert_eq!((script.fired.get(), script.left_out.get()), (1, 2));
    }

    #[test]
    fn an_entry_acts_at_most_so_often_in_a_minute_and_never_without_room() {
        let mut script = Script::on_item(id(1), Count::new(2), false);
        assert!(!script.matched(time(0), false), "too many wait");
        let acts: Vec<bool> = [1, 2, 3, 61].into_iter().map(|at| script.matched(time(at), true)).collect();
        assert_eq!(acts, [true, true, false, true], "counted by the time of the items");
        assert_eq!((script.fired.get(), script.left_out.get()), (3, 2));
    }

    #[test]
    fn the_end_of_a_recording_leaves_what_it_holds_to_judge_and_a_stop_does_not() {
        let armed = Armed::default();
        armed.begin(recording(1));
        armed.arm(recording(1), vec![Script::on_item(id(1), Count::new(1), true)]);
        armed.end();
        assert!(armed.watches(recording(1)) && !armed.goes_on(recording(1)));
        assert_eq!(armed.of_entry(recording(1), id(1), |script| script.matched(time(1), true)), Some(true));
        assert!(matches!(
            armed.shown(id(1), ScriptEntryStateOwned::Idle),
            ScriptEntryStateOwned::Watching { is_on: false, fired, .. } if fired.get() == 1
        ));
        armed.stop();
        assert!(!armed.watches(recording(1)));
        armed.begin(recording(2));
        assert_eq!(armed.of_entry(recording(1), id(1), |_| ()), None, "the next recording counts for itself");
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
