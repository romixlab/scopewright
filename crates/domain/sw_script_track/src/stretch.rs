//! Entries over a span: their runs from the start to the end, one at a time for each, and what is put back at the end.
//!
//! The engine says when play enters a stretch and when it leaves it. The script starts on its own task, so play may leave
//! before the run is there: [leave] waits for the start, stops the run, waits for its `on_end`, and only then lets the
//! next one start.

use crate::engine::{Entry, Left, Met};
use crate::stage::TrackHost;
use crate::track::Track;
use core::future::poll_fn;
use core::task::{Poll, Waker};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use sw_api_types::{EntryRef, SessionTime};
use sw_script_api::{EntryPlace, ScriptRunId};
use sw_scripts::ScriptedSession as _;
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;

/// Whether `entry` is over a span that play enters and leaves.
pub(crate) const fn is_stretch(entry: &Entry) -> bool {
    matches!(entry.place, EntryPlace::Stretch(_))
}

/// The start of a stretch's script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    /// It is under way.
    Begins,
    /// It made this run; `None` when it made none.
    Settled(Option<ScriptRunId>),
}

/// A stretch from its start until its run ended.
#[derive(Debug)]
struct Visit {
    /// When it was to start: a run by hand of the same entry is no visit.
    planned: SessionTime,
    start: Start,
    /// Play left it: its run ends.
    is_left: bool,
    /// Wakes who waits for the start.
    waker: Option<Waker>,
}

/// The stretches of a project whose script was started, until each was left and its run ended.
#[derive(Debug, Default)]
pub(crate) struct Stretches(Mutex<HashMap<EntryRef, Visit>>);

impl Stretches {
    /// Those that play left and whose run did not end yet.
    pub(crate) fn ending(&self) -> Vec<EntryRef> {
        locked(&self.0).iter().filter(|(_, visit)| visit.is_left).map(|(entry, _)| *entry).collect()
    }

    /// Whether play left `entry` and its run did not end yet.
    pub(crate) fn is_left(&self, entry: EntryRef) -> bool {
        locked(&self.0).get(&entry).is_some_and(|visit| visit.is_left)
    }

    /// Notes that the script of `met` is being started.
    pub(crate) fn enter(&self, met: &Met) {
        let visit = Visit {
            planned: met.planned,
            start: Start::Begins,
            is_left: false,
            waker: None,
        };
        locked(&self.0).insert(met.entry.entry, visit);
    }

    /// Notes that the start of `met` made `run`, or none.
    pub(crate) fn settle(&self, met: &Met, run: Option<ScriptRunId>) {
        let waker = {
            let mut visits = locked(&self.0);
            let visit = visits.get_mut(&met.entry.entry).filter(|visit| visit.planned == met.planned);
            let Some(visit) = visit else { return };
            visit.start = Start::Settled(run);
            visit.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Notes that play left `entry`. False when there is nothing to end: it was left already, or was never started.
    pub(crate) fn leave(&self, entry: EntryRef) -> bool {
        let mut visits = locked(&self.0);
        visits.get_mut(&entry).is_some_and(|visit| !std::mem::replace(&mut visit.is_left, true))
    }

    /// The run of `entry` once its start is settled; `None` when it made none.
    async fn settled(&self, entry: EntryRef) -> Option<ScriptRunId> {
        poll_fn(|cx| {
            let mut visits = locked(&self.0);
            let Some(visit) = visits.get_mut(&entry) else {
                return Poll::Ready(None);
            };
            match visit.start {
                Start::Settled(run) => Poll::Ready(run),
                Start::Begins => {
                    visit.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }

    /// Notes that the run of `entry` ended and all is put back: it may start again.
    pub(crate) fn end(&self, entry: EntryRef) {
        locked(&self.0).remove(&entry);
    }

    /// Forgets all: who waits for a start goes on without it.
    pub(crate) fn forget(&self) {
        let gone = std::mem::take(&mut *locked(&self.0));
        gone.into_values().filter_map(|visit| visit.waker).for_each(Waker::wake);
    }
}

/// Ends the run of a stretch that was left, waits until its `on_end` is through, and puts back what it changed of the
/// tiles. Then a start that waits for it goes on.
pub(crate) async fn leave<H: TrackHost>(host: &Arc<H>, session: &Arc<H::Session>, track: &Arc<Track>, left: Left) {
    let runs = &host.scripting().runs;
    if let Some(of) = track.stretches.settled(left.entry).await.and_then(|run| runs.of(run)) {
        // false for one that takes longer than an `on_end` may: a fault of the app, which holds up nobody
        let _is_in_time = runs.end(|run| run.actor == of.actor).await;
    }
    host.tour_ended(session, left.entry);
    track.stretches.end(left.entry);
    session.note(ChangeKind::Scripts);
    track.nudge.nudge();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::{NotStarted, Step};
    use core::pin::pin;
    use core::task::Context;
    use sw_api_types::TimeRange;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_script_api::{EntryPasses, EntryRuns, EntryWays, EntryWhen, ScriptEntryStateOwned, ScriptId};
    use sw_view_api::{PlayCourse, PlayTold};
    use ww_si::Nanos;

    const MS: i64 = 1_000_000;
    const ID: EntryRef = EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 1 });

    fn time(ms: i64) -> SessionTime {
        SessionTime::new(Nanos::new(ms * MS))
    }

    /// The stretch from 100 to 200 ms.
    fn entry() -> Entry {
        Entry {
            entry: ID,
            script: ScriptId(1),
            place: EntryPlace::Stretch(TimeRange { start: time(100), end: time(200) }),
            when: EntryWhen {
                runs: EntryRuns::InPlay,
                ways: EntryWays::Forwards,
                passes: EntryPasses::Each,
            },
        }
    }

    /// Play from `at` told at `when`, both in milliseconds.
    fn plays(track: &Track, at: i64, when: i64) {
        let course = PlayCourse {
            at: time(at),
            when: time(when),
            speed: 1,
            looped: None,
            until: None,
            asked_by: None,
        };
        let _is_new = track.told(PlayTold::Playing(course), None);
    }

    fn look(track: &Track, ms: i64) -> Step {
        track.step(&[entry()], time(ms))
    }

    /// The one start of `step`.
    #[track_caller]
    fn start(step: &Step) -> Met {
        assert_eq!(step.starts.len(), 1, "{step:?}");
        step.starts[0]
    }

    /// How the entry stands while its runs are as `track` was told: nothing is known of them.
    fn state(track: &Track) -> Option<ScriptEntryStateOwned> {
        track.states(|_| None).remove(&ID).map(|(state, _)| state)
    }

    #[test]
    fn a_start_waits_until_the_last_run_ended() {
        let track = Track::default();
        plays(&track, 150, 0);
        track.began(&start(&look(&track, 0)), Ok(ScriptRunId(1)));
        plays(&track, 0, 10);
        assert_eq!(look(&track, 10).left.len(), 1, "a jump out");
        assert_eq!(track.stretches.ending(), [ID]);
        plays(&track, 150, 20);
        assert!(look(&track, 20).starts.is_empty(), "the old run still ends");
        track.stretches.end(ID);
        assert_eq!(start(&look(&track, 30)).planned, time(20), "and it says how late it is");
        assert!(look(&track, 40).starts.is_empty(), "once");
    }

    #[test]
    fn a_start_that_waits_is_dropped_when_play_leaves_again() {
        let track = Track::default();
        plays(&track, 150, 0);
        track.began(&start(&look(&track, 0)), Ok(ScriptRunId(1)));
        plays(&track, 0, 10);
        assert_eq!(look(&track, 10).left.len(), 1);
        plays(&track, 150, 20);
        assert!(look(&track, 20).starts.is_empty());
        plays(&track, 300, 30);
        assert!(look(&track, 30).left.is_empty(), "the one run is left once");
        track.stretches.end(ID);
        assert!(look(&track, 40).starts.is_empty());
    }

    #[test]
    fn one_without_a_free_place_waits_through_a_pause_and_not_past_its_end() {
        let track = Track::default();
        plays(&track, 150, 0);
        track.began(&start(&look(&track, 0)), Err(NotStarted::Full));
        assert_eq!(state(&track), Some(ScriptEntryStateOwned::Waiting));
        let follows = track.told(PlayTold::Paused, None);
        assert!(!follows);
        let step = look(&track, 10);
        assert!(step.starts.is_empty() && step.next.is_some(), "it waits: {step:?}");
        plays(&track, 160, 20);
        track.began(&start(&look(&track, 20)), Err(NotStarted::Full));
        let step = look(&track, 70);
        assert_eq!((step.starts.len(), step.left.len()), (0, 1), "its end came first");
        assert_eq!(state(&track), None);
    }

    #[test]
    fn a_run_that_starts_after_play_left_is_ended() {
        let track = Track::default();
        plays(&track, 150, 0);
        let met = start(&look(&track, 0));
        assert!(track.is_there(&met));
        plays(&track, 0, 10);
        assert_eq!(look(&track, 10).left.len(), 1);
        assert!(!track.is_there(&met), "its script need not go");
        let mut settled = pin!(track.stretches.settled(ID));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(settled.as_mut().poll(&mut cx).is_pending(), "its start is under way");
        track.began(&met, Ok(ScriptRunId(7)));
        assert_eq!(settled.as_mut().poll(&mut cx), Poll::Ready(Some(ScriptRunId(7))));
    }

    #[test]
    fn one_that_did_not_start_is_left_and_tried_at_the_next_play_inside() {
        let track = Track::default();
        plays(&track, 150, 0);
        track.began(&start(&look(&track, 0)), Err(NotStarted::Refused("no worker".to_owned())));
        assert_eq!(look(&track, 10).left.len(), 1, "what it changed is put back");
        track.stretches.end(ID);
        assert!(look(&track, 20).starts.is_empty(), "not again in this play");
        assert!(matches!(state(&track), Some(ScriptEntryStateOwned::Refused { .. })), "and it says why");
        plays(&track, 160, 30);
        assert_eq!(start(&look(&track, 30)).planned, time(30));
    }

    #[test]
    fn a_stretch_whose_window_is_gone_starts_when_play_begins_in_it_again() {
        let track = Track::default();
        plays(&track, 150, 0);
        assert_eq!(look(&track, 0).starts.len(), 1);
        track.unfollowed();
        assert!(track.stretches.ending().is_empty());
        plays(&track, 150, 10);
        let step = look(&track, 10);
        assert_eq!((step.left.len(), step.starts.len()), (0, 1), "nothing is left to end, and it starts anew");
    }

    #[test]
    fn stopped_or_switched_off_it_is_left_also_in_a_pause() {
        let stops: [fn(&Track); 2] = [Track::stop_all, |track| track.switch(false)];
        for stop in stops {
            let track = Track::default();
            plays(&track, 150, 0);
            track.began(&start(&look(&track, 0)), Ok(ScriptRunId(1)));
            let follows = track.told(PlayTold::Paused, None);
            assert!(!follows);
            assert!(look(&track, 10).left.is_empty(), "a pause leaves nothing");
            stop(&track);
            let step = look(&track, 20);
            assert_eq!((step.left.len(), step.next), (1, None), "and its task ends");
        }
    }
}
