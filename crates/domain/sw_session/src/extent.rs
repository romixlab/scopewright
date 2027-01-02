//! Where the recordings of a session lie on its time: what a timeline opens on, and its run.
//!
//! A run that names no clock counts in neither: where it was recorded is not known (PLAT-24), and its own session's
//! time may be a day from the others. A run of made tracks counts to its last item, open or not (SCR-1): a script may
//! keep it open for minutes after, or write nothing into it, and then it lies nowhere.

use crate::{Run, Tape, Tapes};
use sw_api_types::SessionTime;

/// Where the runs of a session lie together on its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunsExtent {
    /// Where the first run starts.
    pub start: SessionTime,
    /// Where the last closed run ends; `None` while none is closed.
    pub end: Option<SessionTime>,
    /// Whether a run grows by itself, such as a recording; one a script fills does not.
    pub open: bool,
}

impl RunsExtent {
    /// The extent of `run` alone.
    fn of(run: &Run) -> Self {
        let end = run.reaches();
        Self { start: run.start(), end, open: end.is_none() }
    }

    /// The extent of both.
    fn with(self, other: Self) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
            open: self.open || other.open,
        }
    }
}

impl Tapes {
    /// The runs whose place on the session's time is known.
    pub(crate) fn placed(&self) -> impl Iterator<Item = &Run> {
        self.list().iter().flat_map(Tape::runs).filter(|run| run.is_placed() && !run.is_blank())
    }

    /// Where the closed runs, and those a script fills, start and end together; `None` without one.
    pub fn runs_span(&self) -> Option<(SessionTime, SessionTime)> {
        let spans = self.placed().filter_map(|run| Some((run.start(), run.reaches()?)));
        spans.reduce(|(s0, e0), (s1, e1)| (s0.min(s1), e0.max(e1)))
    }

    /// Where the runs lie, those still written among them; `None` without one. A file placed later than the session's
    /// time ends after it (FILE-7), and the runs of an earlier session lie before its zero.
    pub fn runs_extent(&self) -> Option<RunsExtent> {
        self.placed().map(RunsExtent::of).reduce(RunsExtent::with)
    }
}

#[cfg(test)]
mod tests {
    use super::RunsExtent;
    use crate::Tapes;
    use crate::fixtures::{act, at, clock, doer, start};
    use std::path::Path;
    use sw_capture::Captures;

    /// A session on the project file at `path`, its calls in session `session`.
    fn on(path: &Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    #[test]
    fn a_run_that_names_no_clock_does_not_widen_the_span_of_a_project_opened_again() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        start(&mut tapes, at(10)).expect("a run");
        tapes.record_act(&act(1, 15), doer("agent-a")).expect("an act");
        tapes.stop_recording(at(30)).expect("it recorded");
        start(&mut tapes, at(5_000)).expect("a run with nothing written");
        tapes.stop_recording(at(6_000)).expect("it recorded");
        assert_eq!(tapes.runs_span(), Some((at(10), at(6_000))), "its own session knows where it is");
        tapes.close_runs(at(6_000)).expect("nothing records");
        tapes.store().expect("stored");
        drop(tapes);
        let tapes = on(&path, 2);
        assert_eq!(tapes.list().iter().map(|tape| tape.runs().len()).sum::<usize>(), 2, "both runs are listed");
        assert_eq!(tapes.runs_span(), Some((at(10), at(30))));
        assert_eq!(tapes.runs_extent(), Some(RunsExtent { start: at(10), end: Some(at(30)), open: false }));
    }

    #[test]
    fn a_run_still_written_opens_the_extent_and_leaves_the_span_to_the_closed_ones() {
        let mut tapes = Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16]);
        assert_eq!(tapes.runs_extent(), None);
        start(&mut tapes, at(10)).expect("a run");
        assert_eq!(tapes.runs_extent(), Some(RunsExtent { start: at(10), end: None, open: true }));
        assert_eq!(tapes.runs_span(), None);
        tapes.stop_recording(at(30)).expect("it recorded");
        start(&mut tapes, at(40)).expect("another run");
        assert_eq!(tapes.runs_extent(), Some(RunsExtent { start: at(10), end: Some(at(30)), open: true }));
        assert_eq!(tapes.runs_span(), Some((at(10), at(30))));
    }
}
