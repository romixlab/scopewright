//! The checks of a project under way: which wait, which began and which did not.

use super::Check;
use super::said::Said;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use sw_actors::Connection;
use sw_api_types::{EntryRef, RunId, TrackId};
use sw_script_api::ENTRIES_MAX;
use sw_session_api::{JobId, ResultLane, SCRIPTED_MAX, ScriptedInfoOwned};
use sw_session_host::lock::locked;

/// A result lane, whichever run its parts read.
pub(super) type Lane = (TrackId, ResultLane);

/// What was started for an entry last.
#[derive(Clone, Copy, Debug)]
pub(super) struct Started {
    pub(super) lane: Lane,
    pub(super) job: JobId,
    pub(super) by: Connection,
    /// The stretch on the clock of its run: moving the recording leaves it as it is.
    pub(super) ticks: Option<(i64, i64)>,
}

/// Why the analyses took a check not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// Its stretch holds no data.
    Empty,
    Error(String),
}

#[derive(Debug, Default)]
struct State {
    /// Those to start, the next first, and for whom.
    queued: VecDeque<(EntryRef, Connection)>,
    started: HashMap<EntryRef, Started>,
    /// Those that did not start, as the version of the entry that was read then.
    refused: HashMap<EntryRef, (EntryRef, Why)>,
    /// Jobs to cancel.
    to_stop: Vec<(JobId, Connection)>,
    said: HashMap<RunId, Said>,
    /// Whether a task starts what is queued.
    has_task: bool,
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
        state.queued.clear();
        if state.has_task {
            state.to_stop = state.started.values().map(|started| (started.job, started.by)).collect();
        }
    }

    /// Queues `entries` for `by`. True when a task is to start them.
    #[must_use = "without a task none starts"]
    pub(super) fn queue(&self, entries: impl Iterator<Item = EntryRef>, by: Connection) -> bool {
        let mut state = locked(&self.state);
        for entry in entries {
            if state.queued.len() < ENTRIES_MAX && state.queued.iter().all(|(queued, _)| *queued != entry) {
                state.queued.push_back((entry, by));
            }
        }
        let starts = !state.has_task && !state.queued.is_empty();
        state.has_task |= starts;
        starts
    }

    /// No task looks after them any more.
    pub(super) fn left(&self) {
        let mut state = locked(&self.state);
        state.has_task = false;
        state.queued.clear();
        state.to_stop.clear();
    }

    /// The jobs to cancel, once.
    pub(super) fn take_stops(&self) -> Vec<(JobId, Connection)> {
        std::mem::take(&mut locked(&self.state).to_stop)
    }

    pub(super) fn has_queued(&self) -> bool {
        !locked(&self.state).queued.is_empty()
    }

    /// The next to start that is not among those `held` back.
    pub(super) fn next(&self, held: &HashSet<EntryRef>) -> Option<(EntryRef, Connection)> {
        locked(&self.state).queued.iter().find(|(entry, _)| !held.contains(entry)).copied()
    }

    /// Notes how the start of the queued `entry` went; `None` for one that is no check any more, or is off.
    pub(super) fn began(&self, entry: EntryRef, how: Option<Result<Started, (EntryRef, Why)>>) {
        let mut state = locked(&self.state);
        let was_queued = state.queued.iter().position(|(queued, _)| *queued == entry);
        if let Some(at) = was_queued {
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

    pub(super) fn started(&self) -> HashMap<EntryRef, Started> {
        locked(&self.state).started.clone()
    }

    /// Whether the task may end, as nothing is queued: the next one queued asks for another.
    pub(super) fn rests(&self) -> bool {
        let mut state = locked(&self.state);
        let rests = state.queued.is_empty() && state.to_stop.is_empty();
        state.has_task = !rests;
        rests
    }

    /// Those that wait to be started, and what `analysed` tells after that. One that starts between the two still waits:
    /// read the other way round, it would neither wait nor have a result.
    pub(super) fn queued_then<T>(&self, analysed: impl FnOnce() -> T) -> (HashSet<EntryRef>, T) {
        let queued = locked(&self.state).queued.iter().map(|(entry, _)| *entry).collect();
        (queued, analysed())
    }

    /// Why `check` did not start, unless it changed since.
    pub(super) fn refused(&self, check: &Check) -> Option<Why> {
        let state = locked(&self.state);
        let (version, why) = state.refused.get(&check.entry)?;
        (*version == check.version).then(|| why.clone())
    }

    /// What the finished result in `run` says, if it was read.
    pub(super) fn said(&self, run: RunId) -> Option<Said> {
        locked(&self.state).said.get(&run).cloned()
    }

    /// Keeps what the finished result in `run` says.
    pub(super) fn keep_said(&self, run: RunId, said: Said) {
        let mut state = locked(&self.state);
        if state.said.len() < SCRIPTED_MAX {
            state.said.insert(run, said);
        }
    }

    /// Forgets what was of other entries than `checks` and of other results than `lanes`.
    pub(super) fn keep(&self, checks: &[Check], lanes: &[ScriptedInfoOwned]) {
        let entries: HashSet<_> = checks.iter().map(|check| check.entry).collect();
        let mut state = locked(&self.state);
        state.started.retain(|entry, _| entries.contains(entry));
        state.refused.retain(|entry, _| entries.contains(entry));
        state.said.retain(|run, _| lanes.iter().any(|part| part.output.run == *run));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};

    fn entry(ordinal: u64) -> EntryRef {
        EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal })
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
    fn one_that_starts_while_the_results_are_read_still_waits() {
        let runs = CheckRuns::default();
        assert!(runs.queue([entry(1)].into_iter(), Connection(1)));
        let (queued, lanes) = runs.queued_then(|| {
            // read just before its lane is made
            let lanes = 0;
            runs.began(entry(1), Some(Ok(started(1))));
            lanes
        });
        assert_eq!((queued, lanes), (HashSet::from([entry(1)]), 0));
        assert!(!runs.has_queued(), "it began");
    }

    #[test]
    fn one_whose_lane_is_computed_is_passed_over() {
        let runs = CheckRuns::default();
        assert!(!runs.has_queued());
        assert!(runs.queue([entry(1), entry(2)].into_iter(), Connection(1)));
        assert_eq!(runs.next(&HashSet::from([entry(1)])), Some((entry(2), Connection(1))));
        assert_eq!(runs.next(&HashSet::from([entry(1), entry(2)])), None);
        assert!(runs.has_queued() && !runs.rests(), "the task waits for it");
    }

    #[test]
    fn a_stop_empties_the_queue_and_ends_what_begins_meanwhile() {
        let runs = CheckRuns::default();
        assert!(runs.queue([entry(1), entry(2), entry(1)].into_iter(), Connection(1)), "a task is to start them");
        assert!(!runs.queue([entry(3)].into_iter(), Connection(1)), "one does");
        runs.began(entry(1), Some(Ok(started(1))));
        assert_eq!(runs.next(&HashSet::new()), Some((entry(2), Connection(1))), "each once");
        runs.stop();
        assert_eq!(runs.next(&HashSet::new()), None);
        runs.began(entry(2), Some(Ok(started(2))));
        assert_eq!(runs.take_stops(), [(JobId(1), Connection(1)), (JobId(2), Connection(1))]);
        assert!(runs.rests());
        assert!(runs.queue([entry(1)].into_iter(), Connection(1)), "and starts again");
    }
}
