//! The checks of a project under way: which wait, which began and which did not.

use crate::check_said::Said;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use sw_actors::Arrived;
use sw_analyses_api::{ResultLane, SCRIPTED_MAX, ScriptedInfoOwned};
use sw_api_types::{EntryRef, RunId, TrackId};
use sw_script_api::ENTRIES_MAX;
use sw_session_api::JobId;
use sw_session_host::lock::locked;

/// A result lane, whichever run its parts read.
pub(crate) type Lane = (TrackId, ResultLane);

/// What was started for an entry last.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Started {
    pub(crate) lane: Lane,
    pub(crate) job: JobId,
    pub(crate) by: Arrived,
    /// The stretch on the clock of its run: moving the recording leaves it as it is.
    pub(crate) ticks: Option<(i64, i64)>,
}

/// Why the analyses took a check not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// Its stretch holds no data.
    Empty,
    Error(String),
}

/// A check on its way from the queue to its job.
#[derive(Clone, Copy, Debug)]
struct Starting {
    entry: EntryRef,
    /// Whether it was asked for once more meanwhile: its job may read what was there before that.
    is_asked_again: bool,
}

#[derive(Debug, Default)]
struct State {
    /// Those to start, the next first, and for whom.
    queued: VecDeque<(EntryRef, Arrived)>,
    /// The one that is starting, still queued.
    starting: Option<Starting>,
    started: HashMap<EntryRef, Started>,
    /// Those that did not start, as the version of the entry that was read then.
    refused: HashMap<EntryRef, (EntryRef, Why)>,
    /// Those that were stopped while they waited to start.
    stopped: HashSet<EntryRef>,
    /// Jobs to cancel.
    to_stop: Vec<(JobId, Arrived)>,
    said: HashMap<RunId, Said>,
    /// Whether a task starts what is queued.
    has_task: bool,
}

/// What was known of the checks before their entries and results were read.
#[derive(Debug)]
pub(crate) struct Before {
    /// Those that waited to be started.
    pub(crate) queued: HashSet<EntryRef>,
    /// Those that had started, did not start or were stopped before.
    begun: HashSet<EntryRef>,
}

/// The checks of a project that run.
#[derive(Debug, Default)]
pub(crate) struct CheckRuns {
    state: Mutex<State>,
}

impl CheckRuns {
    /// Stops them.
    pub(crate) fn stop(&self) {
        let mut state = locked(&self.state);
        let waited: Vec<_> = state.queued.drain(..).map(|(entry, _)| entry).collect();
        state.stopped.extend(waited);
        if state.has_task {
            state.to_stop = state.started.values().map(|started| (started.job, started.by)).collect();
        }
    }

    /// Queues `entries` for `by`. One that waits for a caller who `is_here` no more waits for `by` instead. True when a task is
    /// to start them.
    #[must_use = "without a task none starts"]
    pub(crate) fn queue(&self, entries: impl Iterator<Item = EntryRef>, by: Arrived, is_here: impl Fn(Arrived) -> bool) -> bool {
        let mut state = locked(&self.state);
        for entry in entries {
            state.stopped.remove(&entry);
            if let Some(starting) = state.starting.as_mut().filter(|starting| starting.entry == entry) {
                starting.is_asked_again = true;
            }
            let has_room = state.queued.len() < ENTRIES_MAX;
            match state.queued.iter_mut().find(|(queued, _)| *queued == entry) {
                Some((_, of)) if !is_here(*of) => *of = by,
                Some(_) => {}
                None if has_room => state.queued.push_back((entry, by)),
                None => {}
            }
        }
        let starts = !state.has_task && !state.queued.is_empty();
        state.has_task |= starts;
        starts
    }

    /// No task looks after them any more.
    pub(crate) fn left(&self) {
        let mut state = locked(&self.state);
        state.has_task = false;
        state.starting = None;
        state.queued.clear();
        state.to_stop.clear();
    }

    /// The jobs to cancel, once.
    pub(crate) fn take_stops(&self) -> Vec<(JobId, Arrived)> {
        std::mem::take(&mut locked(&self.state).to_stop)
    }

    pub(crate) fn has_queued(&self) -> bool {
        !locked(&self.state).queued.is_empty()
    }

    /// The next to start that is not among those `held` back. It stays queued until [Self::began].
    pub(crate) fn next(&self, held: &HashSet<EntryRef>) -> Option<(EntryRef, Arrived)> {
        let mut state = locked(&self.state);
        let next = state.queued.iter().find(|(entry, _)| !held.contains(entry)).copied();
        state.starting = next.map(|(entry, _)| Starting { entry, is_asked_again: false });
        next
    }

    /// Notes how the start of the queued `entry` went; `None` for one that is no check any more, or is off. One asked for
    /// again since [Self::next] stays queued and starts once more.
    pub(crate) fn began(&self, entry: EntryRef, how: Option<Result<Started, (EntryRef, Why)>>) {
        let mut state = locked(&self.state);
        let was_queued = state.queued.iter().position(|(queued, _)| *queued == entry);
        let starting = state.starting.take();
        let is_asked_again = starting.is_some_and(|starting| starting.entry == entry && starting.is_asked_again);
        if let Some(at) = was_queued.filter(|_| !is_asked_again) {
            state.queued.remove(at);
        }
        state.refused.remove(&entry);
        match how {
            Some(Ok(started)) => {
                if was_queued.is_none() {
                    // it was stopped while it began
                    state.to_stop.push((started.job, started.by));
                }
                state.started.insert(entry, started);
            }
            Some(Err(refused)) => {
                state.refused.insert(entry, refused);
            }
            None => {}
        }
    }

    /// Whether the check `entry` was stopped while it waited to start, and not asked for since.
    pub(crate) fn was_stopped(&self, entry: EntryRef) -> bool {
        locked(&self.state).stopped.contains(&entry)
    }

    pub(crate) fn started(&self) -> HashMap<EntryRef, Started> {
        locked(&self.state).started.clone()
    }

    /// Whether the task may end, as nothing is queued: the next one queued asks for another.
    pub(crate) fn rests(&self) -> bool {
        let mut state = locked(&self.state);
        let rests = state.queued.is_empty() && state.to_stop.is_empty();
        state.has_task = !rests;
        rests
    }

    /// What is known of the checks, and what `read` tells of their entries and results after that. One that starts between
    /// the two still waits: read the other way round, it would neither wait nor have a result.
    pub(crate) fn read_then<T>(&self, read: impl FnOnce() -> T) -> (Before, T) {
        let before = {
            let state = locked(&self.state);
            Before {
                queued: state.queued.iter().map(|(entry, _)| *entry).collect(),
                begun: state.started.keys().chain(state.refused.keys()).chain(&state.stopped).copied().collect(),
            }
        };
        (before, read())
    }

    /// Why the check `entry`, which is as `version` now, did not start, unless it changed since.
    pub(crate) fn refused(&self, entry: EntryRef, version: EntryRef) -> Option<Why> {
        let state = locked(&self.state);
        let (tried, why) = state.refused.get(&entry)?;
        (*tried == version).then(|| why.clone())
    }

    /// What the finished result in `run` says, if it was read.
    pub(crate) fn said(&self, run: RunId) -> Option<Said> {
        locked(&self.state).said.get(&run).cloned()
    }

    /// Keeps what the finished result in `run` says.
    pub(crate) fn keep_said(&self, run: RunId, said: Said) {
        let mut state = locked(&self.state);
        if state.said.len() < SCRIPTED_MAX {
            state.said.insert(run, said);
        }
    }

    /// Forgets what was of other entries than the checks `entries` and of other results than `lanes`, both read after `before`. An entry
    /// that `before` does not know may have come after the entries were read, and stays.
    pub(crate) fn keep(&self, before: &Before, entries: &HashSet<EntryRef>, lanes: &[ScriptedInfoOwned]) {
        let stays = |entry: &EntryRef| entries.contains(entry) || !before.begun.contains(entry);
        let mut state = locked(&self.state);
        state.started.retain(|entry, _| stays(entry));
        state.refused.retain(|entry, _| stays(entry));
        state.stopped.retain(|entry| stays(entry));
        state.said.retain(|run, _| lanes.iter().any(|part| part.output.run == *run));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::somebody;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};

    fn entry(ordinal: u64) -> EntryRef {
        EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal })
    }

    fn started(lane: u32) -> Started {
        Started {
            lane: (TrackId(2), ResultLane(lane)),
            job: JobId(lane),
            by: somebody(),
            ticks: None,
        }
    }

    #[test]
    fn one_that_starts_while_the_results_are_read_still_waits() {
        let runs = CheckRuns::default();
        assert!(runs.queue([entry(1)].into_iter(), somebody(), |_| true));
        let (before, lanes) = runs.read_then(|| {
            // read just before its lane is made
            let lanes = 0;
            runs.began(entry(1), Some(Ok(started(1))));
            lanes
        });
        assert_eq!((before.queued, lanes), (HashSet::from([entry(1)]), 0));
        assert!(!runs.has_queued(), "it began");
    }

    #[test]
    fn one_put_and_started_after_the_entries_were_read_is_not_forgotten() {
        let runs = CheckRuns::default();
        runs.began(entry(1), Some(Ok(started(1))));
        let (before, checks) = runs.read_then(|| {
            // the first was removed, and the second is not there yet
            let checks = HashSet::new();
            runs.began(entry(2), Some(Ok(started(2))));
            checks
        });
        runs.keep(&before, &checks, &[]);
        assert_eq!(runs.started().into_keys().collect::<Vec<_>>(), [entry(2)], "the removed one alone is forgotten");
    }

    #[test]
    fn one_whose_lane_is_computed_is_passed_over() {
        let runs = CheckRuns::default();
        assert!(!runs.has_queued());
        assert!(runs.queue([entry(1), entry(2)].into_iter(), somebody(), |_| true));
        assert_eq!(runs.next(&HashSet::from([entry(1)])), Some((entry(2), somebody())));
        assert_eq!(runs.next(&HashSet::from([entry(1), entry(2)])), None);
        assert!(runs.has_queued() && !runs.rests(), "the task waits for it");
    }

    #[test]
    fn one_asked_for_again_as_it_starts_starts_once_more() {
        let runs = CheckRuns::default();
        let next = || runs.next(&HashSet::new()).map(|(entry, _)| entry);
        assert!(runs.queue([entry(1)].into_iter(), somebody(), |_| true));
        assert_eq!(next(), Some(entry(1)));
        // its settings changed after its start read them
        assert!(!runs.queue([entry(1)].into_iter(), somebody(), |_| true), "the task is there");
        runs.began(entry(1), Some(Ok(started(1))));
        assert_eq!(next(), Some(entry(1)), "with what is there now");
        runs.began(entry(1), Some(Ok(started(2))));
        assert_eq!(next(), None, "nobody asked a third time");
    }

    #[test]
    fn a_stop_empties_the_queue_and_ends_what_begins_meanwhile() {
        let runs = CheckRuns::default();
        assert!(
            runs.queue([entry(1), entry(2), entry(1)].into_iter(), somebody(), |_| true),
            "a task is to start them"
        );
        assert!(!runs.queue([entry(3)].into_iter(), somebody(), |_| true), "one does");
        runs.began(entry(1), Some(Ok(started(1))));
        assert_eq!(runs.next(&HashSet::new()), Some((entry(2), somebody())), "each once");
        runs.stop();
        assert_eq!(runs.next(&HashSet::new()), None);
        runs.began(entry(2), Some(Ok(started(2))));
        assert_eq!(runs.take_stops(), [(JobId(1), somebody()), (JobId(2), somebody())]);
        assert!(runs.rests());
        assert!(runs.queue([entry(1)].into_iter(), somebody(), |_| true), "and starts again");
    }
}
