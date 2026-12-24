//! How much scripts and agents add to a session (SCR-1): one budget for all of them, so that what they write never
//! fills the disk, nor pushes a recording out of a store that drops its oldest data.

use crate::tapes::Tapes;
use sw_capture::Captures;
use ww_si::Count;
use ww_si::units::Byte;

/// Most bytes scripts and agents add to one session, unless its store drops its oldest data.
pub const ADDED_MAX: Count<Byte, u64> = Count::new(4 << 30);
/// In a store that drops its oldest data they add at most one part in this many of its RAM limit.
const DROPPING_PART: u64 = 4;

/// Scripts and agents added what they may to the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddedFull {
    /// How much they may add.
    pub max: Count<Byte, u64>,
}

impl core::fmt::Display for AddedFull {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "scripts and agents may add {} bytes to this session, and this would go past it", self.max.get())
    }
}

impl core::error::Error for AddedFull {}

impl Tapes {
    /// Counts `bytes` a script or an agent is about to add to the session, whichever call or job writes them.
    ///
    /// Data that is dropped or undone later still counts; [Self::uncount_added] gives back what was never kept. The
    /// count stays over a save to another file, and starts again with another project.
    ///
    /// # Errors
    ///
    /// [AddedFull] when they go past what the session takes: nothing is counted then, and nothing is to be written.
    pub fn count_added(&mut self, bytes: Count<Byte, u64>) -> Result<(), AddedFull> {
        let max = added_max(self.captures());
        let added = self.added.get().checked_add(bytes.get()).filter(|added| *added <= max.get());
        self.added = Count::new(added.ok_or(AddedFull { max })?);
        Ok(())
    }

    /// Gives back `bytes` that [Self::count_added] counted and the store did not keep: a write it refused, or a run
    /// dropped before it was on a tape.
    pub fn uncount_added(&mut self, bytes: Count<Byte, u64>) {
        // another project may have opened since they were counted, whose count they are not in
        self.added = Count::new(self.added.get().saturating_sub(bytes.get()));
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
    fn the_count_goes_along_to_the_store_of_a_save() {
        let mut before = tapes(false);
        before.count_added(ADDED_MAX).expect("all of it");
        let mut after = tapes(false);
        after.go_on_from(&mut before);
        assert_eq!(after.count_added(Count::new(1)), Err(AddedFull { max: ADDED_MAX }));
    }
}
