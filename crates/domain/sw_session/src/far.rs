//! Files that stand far from everything else in the session (FILE-13), such as a log of last month beside a recording of today:
//! each stands at its own date, and a person or an agent may move it near.

use crate::{Run, RunKind, Tapes};
use sw_api_types::{RunId, SessionSpan, SessionTime};

/// The least stretch without data that makes what lies past it far: a day.
pub const FAR: SessionSpan = SessionSpan::new(86_400_000_000_000);

/// Files that stand together, far from the rest of the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FarFiles {
    /// Their runs, the earliest first.
    pub runs: Vec<RunId>,
    /// Where the earliest starts.
    pub start: SessionTime,
    /// How long the stretch without data is between them and the rest of the session.
    pub away: SessionSpan,
    /// Where it starts once they are moved near: after the last run of the rest, or with the one that is still recorded.
    pub near: SessionTime,
}

/// Runs with less than [FAR] between them.
struct Group<'a> {
    runs: Vec<&'a Run>,
    start: SessionTime,
    end: SessionTime,
}

impl Tapes {
    /// The files that stand at least [FAR] from the rest of the session, those that stand together as one, the earliest
    /// first; `now` is where a run that is still written has come to. The rest is what was recorded, or, in a session of
    /// files alone, the one opened first and those near it. Empty for a session whose runs all lie together.
    pub fn far_files(&self, now: SessionTime) -> Vec<FarFiles> {
        let groups = self.groups(now);
        let is_recorded = |group: &Group<'_>| !group.runs.iter().all(|run| self.is_movable(run));
        let (rest, far): (Vec<_>, Vec<_>) = if groups.iter().any(is_recorded) {
            groups.into_iter().partition(is_recorded)
        } else {
            // the runs of a project are numbered as they are begun
            let opened = |group: &Group<'_>| group.runs.iter().map(|run| run.id().nonce).min();
            let first = groups.iter().map(opened).min();
            groups.into_iter().partition(|group| Some(opened(group)) == first)
        };
        let Some(near) = near(&rest) else { return Vec::new() };
        let away = |group: &Group<'_>| rest.iter().map(|other| gap(other.end, group.start).max(gap(group.end, other.start))).min();
        let told = |group: &Group<'_>| {
            let runs = group.runs.iter().map(|run| run.id()).collect();
            Some(FarFiles { runs, start: group.start, away: away(group)?, near })
        };
        far.iter().filter_map(told).collect()
    }

    /// The runs whose place is known in groups with at least [FAR] between them, the earliest first.
    fn groups(&self, now: SessionTime) -> Vec<Group<'_>> {
        let mut runs: Vec<&Run> = self.placed().collect();
        runs.sort_by_key(|run| run.start());
        let mut groups: Vec<Group<'_>> = Vec::new();
        for run in runs {
            let start = run.start();
            let end = run.reaches().unwrap_or(now).max(start);
            match groups.last_mut().filter(|group| gap(group.end, start) < FAR) {
                Some(group) => {
                    group.runs.push(run);
                    group.end = group.end.max(end);
                }
                None => groups.push(Group { runs: vec![run], start, end }),
            }
        }
        groups
    }

    /// Whether `run` is that of a file with a clock of its own, which a move can set anew.
    fn is_movable(&self, run: &Run) -> bool {
        run.kind() == RunKind::File && self.captures().is_file_clock(run.place().clock).unwrap_or(false)
    }
}

/// The time from `end` to `start`.
fn gap(end: SessionTime, start: SessionTime) -> SessionSpan {
    SessionSpan::new(start.raw().saturating_sub(end.raw()))
}

/// Where a file lies near `rest`: at the start of the run that grows still, else after the last; `None` without any.
fn near(rest: &[Group<'_>]) -> Option<SessionTime> {
    let growing = rest.iter().flat_map(|group| &group.runs).filter(|run| run.reaches().is_none());
    growing.map(|run| run.start()).max().or_else(|| rest.iter().map(|group| group.end).max())
}

#[cfg(test)]
mod tests {
    use super::{FAR, FarFiles};
    use crate::fixtures::{at, clock, start};
    use crate::{Joins, Tapes};
    use sw_api_types::{RunId, SessionSpan, SessionTime};
    use sw_capture::{Captures, Tick, TickSpan};

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    /// A file of 20 ns that stands at `from`.
    fn file(tapes: &mut Tapes, from: SessionTime) -> RunId {
        let run = tapes.begin_file(&Joins::Gathering, None, from).expect("begun");
        let span = TickSpan::new(Tick(0), Tick(20)).expect("a span");
        tapes.add_file(run, Joins::Gathering, span).expect("added").run
    }

    #[test]
    fn files_a_day_from_the_rest_are_far_together() {
        let mut tapes = tapes();
        let long_ago = at(-40 * FAR.get());
        let first = file(&mut tapes, long_ago);
        assert!(tapes.far_files(at(0)).is_empty(), "a file alone is far from nothing");
        let second = file(&mut tapes, at(-40 * FAR.get() + 1_000));
        start(&mut tapes, at(5)).expect("recording");
        let runs = vec![first, second];
        let away = SessionSpan::new(40 * FAR.get() - 1_000 - 20 + 5);
        let found = tapes.far_files(at(30));
        assert_eq!(
            found,
            [FarFiles { runs: runs.clone(), start: long_ago, away, near: at(5) }],
            "with the recording that runs"
        );
        tapes.stop_recording(at(40)).expect("recorded");
        let found = tapes.far_files(at(50));
        assert_eq!(
            found,
            [FarFiles { runs: runs.clone(), start: long_ago, away, near: at(40) }],
            "after the last other run"
        );
        tapes.move_file_runs(&runs, at(40)).expect("moved");
        assert!(tapes.far_files(at(50)).is_empty(), "all lies together");
    }

    #[test]
    fn of_files_alone_the_one_opened_first_is_the_rest() {
        for (first, second) in [(-40, 0), (0, -40)] {
            let mut tapes = tapes();
            let kept = file(&mut tapes, at(first * FAR.get()));
            let later = file(&mut tapes, at(second * FAR.get()));
            let found = tapes.far_files(at(50));
            let [far] = found.as_slice() else {
                panic!("one of the two: {found:?}")
            };
            assert_eq!((far.runs.as_slice(), far.near), ([later].as_slice(), at(first * FAR.get() + 20)), "beside {kept:?}");
        }
    }
}
