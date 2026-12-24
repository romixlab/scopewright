//! How much scripts and agents add to a session (SCR-1): one budget for all of them, so that what they write never
//! fills the disk, nor pushes a recording out of a store that drops its oldest data.

use crate::tape_error::{AddedFull, mib};
use crate::tapes::Tapes;
use std::collections::BTreeMap;
use sw_api_types::RunId;
use sw_capture::Captures;
use ww_si::Count;
use ww_si::units::Byte;

/// In a store that drops its oldest data they add at most one part in this many of its RAM limit.
const DROPPING_PART: u64 = 4;

/// Who adds to a session, as a refusal names what used the limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddedBy {
    /// An agent's own calls.
    Agents,
    /// Scripts, their decoders included.
    Scripts,
    /// The results of analyses, those of analysis scripts included.
    Analyses,
}

/// What each of [AddedBy] added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Used {
    agents: Count<Byte, u64>,
    scripts: Count<Byte, u64>,
    analyses: Count<Byte, u64>,
}

impl Used {
    /// All of it.
    fn sum(&self) -> Count<Byte, u64> {
        self.agents.saturating_add(self.scripts).saturating_add(self.analyses)
    }

    /// What `by` added.
    fn of(&mut self, by: AddedBy) -> &mut Count<Byte, u64> {
        match by {
            AddedBy::Agents => &mut self.agents,
            AddedBy::Scripts => &mut self.scripts,
            AddedBy::Analyses => &mut self.analyses,
        }
    }
}

impl core::fmt::Display for Used {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "agents {}, scripts {}, analyses {}", mib(self.agents), mib(self.scripts), mib(self.analyses))
    }
}

/// What scripts and agents added to a session.
#[derive(Clone, Debug, Default)]
pub(crate) struct Added {
    used: Used,
    /// What of the analyses lies in runs whose memory the store may let go, such as a result another one replaces.
    runs: BTreeMap<RunId, Count<Byte, u64>>,
}

impl Tapes {
    /// Counts `bytes` that `by` is about to add to the session, whichever call or job writes them. All of them
    /// together add at most `max`, the setting `session.added_max`, or less where the store drops its oldest data.
    ///
    /// Data that is dropped or undone later still counts, but for what the store let go of: [Self::uncount_added] and
    /// [Self::uncount_run] give that back. The count stays over a save to another file, and starts again with another project.
    ///
    /// # Errors
    ///
    /// [AddedFull] when they go past what the session takes: nothing is counted then, and nothing is to be written.
    pub fn count_added(&mut self, (by, max): (AddedBy, Count<Byte, u64>), bytes: Count<Byte, u64>) -> Result<(), AddedFull> {
        let bound = self.captures().memory_max().filter(|_| drops_now(self.captures()));
        let part = bound.map(|bound| Count::new(bound.get() / DROPPING_PART)).filter(|part| *part < max);
        let max = part.unwrap_or(max);
        let used = self.added.used;
        if used.sum().get().checked_add(bytes.get()).is_none_or(|sum| sum > max.get()) {
            return Err(AddedFull { max, used, is_of_memory: part.is_some() });
        }
        let of = self.added.used.of(by);
        *of = of.saturating_add(bytes);
        Ok(())
    }

    /// Gives back `bytes` that [Self::count_added] counted for `by` and the store did not keep: a write it refused, or
    /// a run dropped before it was on a tape.
    pub fn uncount_added(&mut self, by: AddedBy, bytes: Count<Byte, u64>) {
        // another project may have opened since they were counted, whose count they are not in
        let of = self.added.used.of(by);
        *of = Count::new(of.get().saturating_sub(bytes.get()));
    }

    /// Notes that `bytes` of what [Self::count_added] counted for analyses lie in `run`, in place of what was noted.
    pub fn note_run(&mut self, run: RunId, bytes: Count<Byte, u64>) {
        self.added.runs.insert(run, bytes);
    }

    /// Gives back what [Self::note_run] noted of `run`, which the store discarded; nothing for a run not noted.
    pub fn uncount_run(&mut self, run: RunId) {
        if let Some(bytes) = self.added.runs.remove(&run) {
            self.uncount_added(AddedBy::Analyses, bytes);
        }
    }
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
    use super::AddedBy::{Agents, Analyses, Scripts};
    use super::{AddedBy, AddedFull, Byte};
    use crate::Tapes;
    use crate::fixtures::clock;
    use sw_capture::Captures;
    use ww_si::Count;

    /// The RAM limit of the stores here.
    const MEMORY_MAX: u64 = 4 << 20;
    /// The setting here.
    const ADDED_MAX: Count<Byte, u64> = Count::new(4 << 30);

    /// Tapes in a store that `drops` its oldest data at [MEMORY_MAX], or stops there.
    fn tapes(drops: bool) -> Tapes {
        let captures = Captures::kept(Count::new(MEMORY_MAX), drops, 1, clock([7; 16])).expect("a store in memory");
        Tapes::new(captures, [7; 16])
    }

    /// Counts `bytes` for `by`; the limit when they go past it.
    fn count(tapes: &mut Tapes, by: AddedBy, bytes: u64) -> Result<(), Count<Byte, u64>> {
        tapes.count_added((by, ADDED_MAX), Count::new(bytes)).map_err(|full: AddedFull| full.max)
    }

    #[test]
    fn what_goes_past_the_budget_is_refused_and_not_counted() {
        let mut tapes = tapes(false);
        let full = Err(ADDED_MAX);
        count(&mut tapes, Agents, ADDED_MAX.get() - 10).expect("below it");
        assert_eq!(count(&mut tapes, Agents, 11), full, "one byte past it");
        assert_eq!(count(&mut tapes, Agents, u64::MAX), full, "more than a count holds");
        count(&mut tapes, Agents, 10).expect("a refused call counted nothing");
        assert_eq!(count(&mut tapes, Agents, 1), full, "all of it used");
        tapes.uncount_added(Agents, Count::new(1));
        count(&mut tapes, Agents, 1).expect("what was given back counts again");
    }

    #[test]
    fn a_store_that_drops_takes_a_quarter_of_its_limit_until_it_spills() {
        let mut tapes = tapes(true);
        let quarter = Count::new(MEMORY_MAX / 4);
        count(&mut tapes, Agents, quarter.get()).expect("a quarter");
        assert_eq!(count(&mut tapes, Agents, 1), Err(quarter));
        let folder = tempfile::tempdir().expect("a scratch folder");
        tapes.captures().spill(&folder.path().join("spilled.wwt")).expect("it moves to disk");
        count(&mut tapes, Agents, 1).expect("on disk it keeps all");
    }

    #[test]
    fn a_run_the_store_let_go_of_is_given_back_once() {
        let mut tapes = tapes(false);
        let run = tapes.captures().begin_file(1, tapes.captures().file_clock(1), None).expect("a run").id();
        count(&mut tapes, Analyses, ADDED_MAX.get()).expect("all of it");
        tapes.note_run(run, Count::new(5));
        tapes.note_run(run, Count::new(10));
        tapes.uncount_run(run);
        tapes.uncount_run(run);
        count(&mut tapes, Agents, 10).expect("as much as the run took");
        assert_eq!(count(&mut tapes, Agents, 1), Err(ADDED_MAX), "and no more");
    }

    #[test]
    fn the_count_goes_along_to_the_store_of_a_save() {
        let mut before = tapes(false);
        count(&mut before, Agents, ADDED_MAX.get()).expect("all of it");
        let mut after = tapes(false);
        after.go_on_from(&mut before);
        assert_eq!(count(&mut after, Scripts, 1), Err(ADDED_MAX));
    }

    #[test]
    fn a_refusal_names_what_used_the_limit_and_where_to_raise_it() {
        let mut stops = tapes(false);
        count(&mut stops, Agents, 1 << 30).expect("below it");
        count(&mut stops, Scripts, 1 << 29).expect("below it");
        count(&mut stops, Analyses, 1 << 20).expect("below it");
        let told = stops.count_added((Scripts, ADDED_MAX), ADDED_MAX).expect_err("past it").to_string();
        for part in [
            "agents 1024.0 MiB",
            "scripts 512.0 MiB",
            "analyses 1.0 MiB",
            "of 4096.0 MiB",
            "session.added_max",
        ] {
            assert!(told.contains(part), "{part}: {told}");
        }
        let told = tapes(true).count_added((Scripts, ADDED_MAX), ADDED_MAX).expect_err("past it").to_string();
        for part in ["of 1.0 MiB", "Save the project", "session.memory_max"] {
            assert!(told.contains(part), "{part}: {told}");
        }
        tapes(true)
            .count_added((Scripts, Count::new(5)), Count::new(6))
            .expect_err("a smaller setting holds there too");
    }
}
