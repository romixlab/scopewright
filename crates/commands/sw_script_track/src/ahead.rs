//! Scripts prepared ahead of their time, so that one starts on it (SCR-13).

use crate::engine::Met;
use crate::track::By;
use std::collections::BTreeMap;
use std::sync::Mutex;
use sw_api_types::{EntryRef, SessionTime};
use sw_script_api::ScriptId;
use sw_scripts::Prepared;
use sw_session_host::lock::locked;
use ww_si::Nanos;

/// How long before its time a script is made ready.
pub(crate) const AHEAD_MAX: Nanos<i64> = Nanos::new(2_000_000_000);
/// How many scripts of a project stand ready at once.
pub(crate) const PREPARED_MAX: usize = 2;

/// The runs of a project that stand ready, at most one for an entry. `P` is a run; dropped, it ends.
#[derive(Debug)]
pub(crate) struct Ahead<P = Prepared>(Mutex<Slots<P>>);

#[derive(Debug)]
struct Slots<P> {
    of: BTreeMap<EntryRef, Slot<P>>,
    /// The number of the last preparation.
    last: u64,
}

/// The preparation of one entry.
#[derive(Debug)]
struct Slot<P> {
    number: u64,
    /// The start it is for.
    of: Start,
    planned: SessionTime,
    run: Making<P>,
}

/// What a run was made ready for. One made for another start is of no use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Start {
    script: ScriptId,
    by: By,
    speed: i8,
}

#[derive(Debug)]
enum Making<P> {
    UnderWay,
    Ready(P),
    /// It did not work, and is not tried again for the same time: the entry starts late.
    Failed,
}

/// A preparation under way, for [Ahead::made].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Turn {
    entry: EntryRef,
    number: u64,
}

impl<P> Default for Ahead<P> {
    fn default() -> Self {
        Self(Mutex::new(Slots { of: BTreeMap::new(), last: 0 }))
    }
}

impl<P> Ahead<P> {
    /// Notes that a run is made ready for `met`, which plays for `by`. `None` when one is under way or stands ready for it,
    /// when it did not work, and when as many as may stand ready.
    pub(crate) fn begins(&self, met: &Met, by: By) -> Option<Turn> {
        let entry = met.entry.entry;
        let of = Start { script: met.entry.script, by, speed: met.speed };
        // a run dropped here ends once the lock is free
        let old;
        let turn = {
            let mut slots = locked(&self.0);
            if slots.of.get(&entry).is_some_and(|had| had.serves(of, met.planned)) {
                return None;
            }
            old = slots.of.remove(&entry);
            if slots.of.len() >= PREPARED_MAX {
                None
            } else {
                slots.last += 1;
                let number = slots.last;
                let slot = Slot { number, of, planned: met.planned, run: Making::UnderWay };
                slots.of.insert(entry, slot);
                Some(Turn { entry, number })
            }
        };
        drop(old);
        turn
    }

    /// Takes what the preparation `turn` made, `None` when it did not work. It ends when nobody waits for it any more.
    pub(crate) fn made(&self, turn: Turn, run: Option<P>) {
        let mut run = run;
        let mut slots = locked(&self.0);
        if let Some(slot) = slots.of.get_mut(&turn.entry).filter(|slot| slot.number == turn.number) {
            slot.run = run.take().map_or(Making::Failed, Making::Ready);
        }
        // before a run that is left over ends
        drop(slots);
        drop(run);
    }

    /// The run that stands ready for `met`, which plays for `by`. One that is not ready by now, or was made for another
    /// start, ends.
    pub(crate) fn take(&self, met: &Met, by: By) -> Option<P> {
        let slot = locked(&self.0).of.remove(&met.entry.entry)?;
        match slot.run {
            Making::Ready(run) if slot.of.script == met.entry.script && slot.of.by == by => Some(run),
            Making::Ready(_) | Making::UnderWay | Making::Failed => None,
        }
    }

    /// Ends every run that stands ready but those for `still`.
    pub(crate) fn keep(&self, still: &[EntryRef]) {
        let gone: Vec<_> = locked(&self.0).of.extract_if(.., |entry, _| !still.contains(entry)).collect();
        // they end here, once the lock is free
        drop(gone);
    }

    /// Ends every run that stands ready.
    pub(crate) fn stop(&self) {
        self.keep(&[]);
    }
}

impl<P> Slot<P> {
    /// Whether nothing is to be made ready for the start `of`, due at `planned`. A correction of the course moves that time
    /// a little, which changes nothing for a run.
    fn serves(&self, of: Start, planned: SessionTime) -> bool {
        self.of == of
            && match self.run {
                Making::UnderWay | Making::Ready(_) => true,
                Making::Failed => self.planned == planned,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Entry;
    use crate::fake::somebody;
    use std::sync::Arc;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_script_api::{EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen};

    fn person() -> By {
        By { who: somebody(), is_agents: false }
    }

    fn time(at: i64) -> SessionTime {
        SessionTime::new(Nanos::new(at))
    }

    /// The entry `ordinal` as play meets it at `planned`.
    fn met(ordinal: u64, planned: i64) -> Met {
        let when = EntryWhen {
            runs: EntryRuns::InPlay,
            ways: EntryWays::Forwards,
            passes: EntryPasses::Each,
        };
        let entry = Entry {
            entry: EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal }),
            script: ScriptId(1),
            place: EntryPlace::Moment(time(planned)),
            when,
        };
        Met { entry, planned: time(planned), speed: 1 }
    }

    /// A run made ready for `met`, held by `ahead` alone: it ended when nobody else holds it.
    fn ready(ahead: &Ahead<Arc<()>>, met: &Met) -> Arc<()> {
        let run = Arc::new(());
        let turn = ahead.begins(met, person()).expect("nothing is under way for it");
        ahead.made(turn, Some(run.clone()));
        run
    }

    fn is_over(run: &Arc<()>) -> bool {
        Arc::strong_count(run) == 1
    }

    #[test]
    fn one_run_is_made_ready_for_a_start_and_taken_once() {
        let ahead = Ahead::default();
        let run = ready(&ahead, &met(1, 100));
        assert_eq!(ahead.begins(&met(1, 101), person()), None, "a corrected course wants no other run");
        let taken = ahead.take(&met(1, 101), person()).expect("it stands ready");
        assert!(Arc::ptr_eq(&taken, &run), "the one that was made");
        assert_eq!(ahead.take(&met(1, 101), person()), None);
        assert!(ahead.begins(&met(1, 300), person()).is_some(), "the next pass of a loop has its own");
    }

    #[test]
    fn at_most_two_stand_ready() {
        let ahead = Ahead::default();
        let (first, _second) = (ready(&ahead, &met(1, 100)), ready(&ahead, &met(2, 200)));
        assert_eq!(ahead.begins(&met(3, 300), person()), None);
        ahead.keep(&[met(2, 200).entry.entry]);
        assert!(is_over(&first), "one that is not due any more ends");
        assert!(ahead.begins(&met(3, 300), person()).is_some(), "it leaves its place");
    }

    #[test]
    fn a_run_that_comes_too_late_ends() {
        let ahead = Ahead::default();
        let turn = ahead.begins(&met(1, 100), person()).expect("nothing is under way for it");
        assert_eq!(ahead.take(&met(1, 100), person()), None, "it is not ready at its time");
        let next = ahead.begins(&met(1, 200), person()).expect("the next pass");
        let run = Arc::new(());
        ahead.made(turn, Some(run.clone()));
        assert!(is_over(&run), "the late one is not taken for the next");
        ahead.stop();
        ahead.made(next, Some(run.clone()));
        assert!(is_over(&run), "nor one made while all ended");
    }

    #[test]
    fn a_run_made_for_another_start_ends() {
        let ahead = Ahead::default();
        let agent = By { is_agents: true, ..person() };
        let run = ready(&ahead, &met(1, 100));
        assert_eq!(ahead.take(&met(1, 100), agent), None, "an agent plays by its own permissions");
        assert!(is_over(&run), "nobody else gets it");
        let run = ready(&ahead, &met(1, 100));
        assert!(
            ahead.begins(&Met { speed: 2, ..met(1, 100) }, person()).is_some(),
            "another speed is asked about again"
        );
        assert!(is_over(&run), "the one for the old speed ends");
    }

    #[test]
    fn what_did_not_work_is_tried_again_for_another_time_only() {
        let ahead = Ahead::<Arc<()>>::default();
        let turn = ahead.begins(&met(1, 100), person()).expect("nothing is under way for it");
        ahead.made(turn, None);
        assert_eq!(ahead.begins(&met(1, 100), person()), None);
        assert_eq!(ahead.take(&met(1, 100), person()), None);
        assert!(ahead.begins(&met(1, 200), person()).is_some());
    }
}
