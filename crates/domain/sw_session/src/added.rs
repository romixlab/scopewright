//! How much scripts and agents add to a session (SCR-1): one budget for all of them, so that what they write never
//! fills the disk, nor pushes a recording out of a store that drops its oldest data.

use crate::tape_error::AddedFull;
use crate::tapes::Tapes;
use std::collections::BTreeMap;
use sw_api_types::RunId;
use sw_capture::Captures;
use ww_si::Count;
use ww_si::units::Byte;

/// Most bytes scripts and agents add to one session, unless its store drops its oldest data.
const ADDED_MAX: Count<Byte, u64> = Count::new(4 << 30);
/// In a store that drops its oldest data they add at most one part in this many of its RAM limit.
const DROPPING_PART: u64 = 4;

/// What scripts and agents added to a session.
#[derive(Clone, Debug, Default)]
pub(crate) struct Added {
    /// All of it.
    bytes: Count<Byte, u64>,
    /// What of it lies in runs whose memory the store may let go, such as a result another one replaces.
    runs: BTreeMap<RunId, Count<Byte, u64>>,
}

impl Tapes {
    /// Counts `bytes` a script or an agent is about to add to the session, whichever call or job writes them.
    ///
    /// Data that is dropped or undone later still counts, but for what the store let go of: [Self::uncount_added] and
    /// [Self::uncount_run] give that back. The count stays over a save to another file, and starts again with another project.
    ///
    /// # Errors
    ///
    /// [AddedFull] when they go past what the session takes: nothing is counted then, and nothing is to be written.
    pub fn count_added(&mut self, bytes: Count<Byte, u64>) -> Result<(), AddedFull> {
        let max = added_max(self.captures());
        let added = self.added.bytes.get().checked_add(bytes.get()).filter(|added| *added <= max.get());
        self.added.bytes = Count::new(added.ok_or(AddedFull { max })?);
        Ok(())
    }

    /// Gives back `bytes` that [Self::count_added] counted and the store did not keep: a write it refused, or a run
    /// dropped before it was on a tape.
    pub fn uncount_added(&mut self, bytes: Count<Byte, u64>) {
        // another project may have opened since they were counted, whose count they are not in
        self.added.bytes = Count::new(self.added.bytes.get().saturating_sub(bytes.get()));
    }

    /// Notes that `bytes` of what [Self::count_added] counted lie in `run`, in place of what was noted of it.
    pub fn note_run(&mut self, run: RunId, bytes: Count<Byte, u64>) {
        self.added.runs.insert(run, bytes);
    }

    /// Gives back what [Self::note_run] noted of `run`, which the store discarded; nothing for a run not noted.
    pub fn uncount_run(&mut self, run: RunId) {
        if let Some(bytes) = self.added.runs.remove(&run) {
            self.uncount_added(bytes);
        }
    }
}

/// How much scripts and agents may add to `captures`.
fn added_max(captures: &Captures) -> Count<Byte, u64> {
    let bound = captures.memory_max().filter(|_| drops_now(captures));
    bound.map_or(ADDED_MAX, |bound| Count::new(ADDED_MAX.get().min(bound.get() / DROPPING_PART)))
}

/// Whether `captures` drops its oldest data at its limit; one that spilled to disk keeps all.
fn drops_now(captures: &Captures) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    if captures.spilled_to().is_some() {
        return false;
    }
    captures.drops()
}

#[cfg(test)]
mod tests {
    use super::{ADDED_MAX, AddedFull};
    use crate::Tapes;
    use crate::fixtures::clock;
    use sw_capture::Captures;
    use ww_si::Count;

    /// The RAM limit of the stores here.
    const MEMORY_MAX: u64 = 4 << 20;

    /// Tapes in a store that `drops` its oldest data at [MEMORY_MAX], or stops there.
    fn tapes(drops: bool) -> Tapes {
        let captures = Captures::kept(Count::new(MEMORY_MAX), drops, 1, clock([7; 16])).expect("a store in memory");
        Tapes::new(captures, [7; 16])
    }

    #[test]
    fn what_goes_past_the_budget_is_refused_and_not_counted() {
        let mut tapes = tapes(false);
        let full = Err(AddedFull { max: ADDED_MAX });
        tapes.count_added(Count::new(ADDED_MAX.get() - 10)).expect("below it");
        assert_eq!(tapes.count_added(Count::new(11)), full, "one byte past it");
        assert_eq!(tapes.count_added(Count::new(u64::MAX)), full, "more than a count holds");
        tapes.count_added(Count::new(10)).expect("a refused call counted nothing");
        assert_eq!(tapes.count_added(Count::new(1)), full, "all of it used");
        tapes.uncount_added(Count::new(1));
        tapes.count_added(Count::new(1)).expect("what was given back counts again");
    }

    #[test]
    fn a_store_that_drops_takes_a_quarter_of_its_limit_until_it_spills() {
        let mut tapes = tapes(true);
        let quarter = Count::new(MEMORY_MAX / 4);
        tapes.count_added(quarter).expect("a quarter");
        assert_eq!(tapes.count_added(Count::new(1)), Err(AddedFull { max: quarter }));
        let folder = tempfile::tempdir().expect("a scratch folder");
        tapes.captures().spill(&folder.path().join("spilled.wwt")).expect("it moves to disk");
        tapes.count_added(Count::new(1)).expect("on disk it keeps all");
    }

    #[test]
    fn a_run_the_store_let_go_of_is_given_back_once() {
        let mut tapes = tapes(false);
        let run = tapes.captures().begin_file(1, tapes.captures().file_clock(1), None).expect("a run").id();
        tapes.count_added(ADDED_MAX).expect("all of it");
        tapes.note_run(run, Count::new(5));
        tapes.note_run(run, Count::new(10));
        tapes.uncount_run(run);
        tapes.uncount_run(run);
        tapes.count_added(Count::new(10)).expect("as much as the run took");
        assert_eq!(tapes.count_added(Count::new(1)), Err(AddedFull { max: ADDED_MAX }), "and no more");
    }

    #[test]
    fn the_count_goes_along_to_the_store_of_a_save() {
        let mut before = tapes(false);
        before.count_added(ADDED_MAX).expect("all of it");
        let mut after = tapes(false);
        after.go_on_from(&mut before);
        assert_eq!(after.count_added(Count::new(1)), Err(AddedFull { max: ADDED_MAX }));
    }
}
