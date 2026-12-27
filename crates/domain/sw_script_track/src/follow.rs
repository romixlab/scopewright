//! The task that follows the play of one project and starts what is due.

use crate::engine::{Entry, Left, Met};
use crate::track::Track;
use core::future::poll_fn;
use core::pin::pin;
use core::task::Poll;
use std::sync::Arc;
use sw_api_types::SessionTime;
use wire_weaver::call::BoxFuture;

/// What the task needs of the app: a clock, the entries, and scripts that start. The tests have one of their own
/// (`FakeStage`).
pub trait Stage: Send + Sync + 'static {
    /// The session time now.
    fn now(&self) -> SessionTime;

    /// Ready once the session time reaches `at`.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()>;

    /// The entries that are on and have a place; `None` once the project closed.
    fn entries(&self) -> Option<Arc<[Entry]>>;

    /// Begins to start `met`, and tells `track` how that went. It never waits for it.
    fn begin(&self, track: &Arc<Track>, met: Met);

    /// Begins to end the run of a stretch that play left. It never waits for it.
    fn leave(&self, track: &Arc<Track>, left: Left);

    /// Begins to make the script of `met` ready, which is due soon; asked at each look until then. It never waits for it.
    fn prepare(&self, track: &Arc<Track>, met: Met);

    /// Tells the callers that follow the session that an entry went another way.
    fn changed(&self);
}

/// Follows the play of `track` until it pauses or its project closes.
pub async fn follow(stage: impl Stage, track: Arc<Track>) {
    loop {
        let Some(entries) = stage.entries() else {
            track.ahead.stop();
            track.unfollowed();
            return;
        };
        let step = track.step(&entries, stage.now());
        for left in step.left {
            stage.leave(&track, left);
        }
        // before anything is made ready: in a short loop the next pass takes the place of the one that starts
        for met in step.starts {
            stage.begin(&track, met);
        }
        for met in step.soon {
            stage.prepare(&track, met);
        }
        if step.is_changed {
            stage.changed();
        }
        let Some(next) = step.next else {
            // a pause: what stands ready is due at no time any more
            track.ahead.stop();
            return;
        };
        let mut time = pin!(stage.sleep_until(next));
        poll_fn(|cx| {
            if track.nudge.poll(cx).is_ready() {
                return Poll::Ready(());
            }
            time.as_mut().poll(cx)
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::{Entry, Left, LeftWhy, Met};
    use crate::fake::FakePlay;
    use crate::follow::Stage as _;
    use crate::track::NotStarted;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_api_types::{EntryRef, SessionTime, TimeRange};
    use sw_script_api::{
        EntriesSwitch, EntryPasses, EntryPlace, EntryRuns, EntrySkipped, EntryWays, EntryWhen, ScriptEntryStateOwned, ScriptId,
    };
    use sw_view_api::{PlayCourse, PlayTold};
    use ww_si::{Millis, Nanos};

    const MS: i64 = 1_000_000;

    fn time(ms: i64) -> SessionTime {
        SessionTime::new(Nanos::new(ms * MS))
    }

    fn id(ordinal: u64) -> EntryRef {
        EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal })
    }

    fn moment(number: u64, ms: i64) -> Entry {
        let when = EntryWhen {
            runs: EntryRuns::InPlay,
            ways: EntryWays::Forwards,
            passes: EntryPasses::Each,
        };
        Entry {
            entry: id(number),
            script: ScriptId(1),
            place: EntryPlace::Moment(time(ms)),
            when,
        }
    }

    /// Play forwards from the place `at`, told at `when`, both in milliseconds.
    fn plays(at: i64, when: i64) -> PlayTold {
        PlayTold::Playing(PlayCourse {
            at: time(at),
            when: time(when),
            speed: 1,
            looped: None,
            until: None,
            asked_by: None,
        })
    }

    fn state(play: &FakePlay, entry: u64) -> Option<(ScriptEntryStateOwned, Option<Millis<u32>>)> {
        play.track.states(|_| None).remove(&id(entry))
    }

    #[test]
    fn each_moment_starts_on_its_time_while_the_timeline_plays() {
        let mut play = FakePlay::default();
        play.stage.put(&[moment(1, 30), moment(2, 480)]);
        play.told(plays(0, 0), false);
        play.go_to(time(1000));
        assert_eq!(play.stage.started(), [(id(1), time(30)), (id(2), time(480))]);
        assert!(matches!(state(&play, 1), Some((ScriptEntryStateOwned::Ran(_), Some(late))) if late == Millis::new(0)));
        play.told(PlayTold::Paused, false);
        assert!(!play.is_followed(), "nothing is left to follow");
    }

    #[test]
    fn what_is_due_soon_is_made_ready_once_and_before_its_time() {
        let mut play = FakePlay::default();
        play.stage.put(&[moment(1, 3000), moment(2, 1000), moment(3, 1500), moment(4, 1700)]);
        play.told(plays(0, 0), false);
        assert_eq!(play.stage.prepared(), [(id(2), time(0)), (id(3), time(0))], "two at most");
        play.go_to(time(2900));
        let ready: Vec<_> = play.stage.prepared().into_iter().map(|(entry, _)| entry).collect();
        assert_eq!(ready, [id(2), id(3), id(4), id(1)]);
        assert_eq!(play.stage.started().len(), 3, "making one ready starts nothing");
    }

    #[test]
    fn a_script_is_made_ready_two_seconds_ahead() {
        let mut play = FakePlay::default();
        play.stage.put(&[moment(1, 5000)]);
        play.told(plays(0, 0), false);
        play.go_to(time(2900));
        assert_eq!(play.stage.prepared(), []);
        play.go_to(time(4900));
        assert_eq!(play.stage.prepared(), [(id(1), time(3000))]);
    }

    #[test]
    fn a_short_loop_makes_the_next_pass_ready_as_one_starts() {
        let mut play = FakePlay::default();
        play.stage.put(&[moment(1, 500)]);
        let PlayTold::Playing(course) = plays(0, 0) else {
            unreachable!("it plays")
        };
        let looped = Some(TimeRange { start: time(0), end: time(1000) });
        play.told(PlayTold::Playing(PlayCourse { looped, ..course }), false);
        play.go_to(time(1600));
        assert_eq!(play.stage.started(), [(id(1), time(500)), (id(1), time(1500))]);
        assert_eq!(play.stage.prepared(), [(id(1), time(0)), (id(1), time(500)), (id(1), time(1500))]);
    }

    #[test]
    fn what_stands_ready_ends_with_a_jump_a_pause_and_a_switch() {
        let ends: [fn(&mut FakePlay); 5] = [
            |play| play.told(plays(5000, 200), false),
            |play| play.told(PlayTold::Paused, false),
            |play| {
                play.track.switch(false);
                play.go_to(time(300));
            },
            |play| {
                play.stage.put(&[moment(1, 9000)]);
                play.go_to(time(300));
            },
            |play| {
                play.stage.close();
                play.go_to(time(300));
            },
        ];
        for (number, end) in ends.into_iter().enumerate() {
            let mut play = FakePlay::default();
            play.stage.put(&[moment(1, 1000)]);
            play.told(plays(0, 0), false);
            play.go_to(time(100));
            let by = play.track.by().expect("it plays for somebody");
            let met = Met { entry: moment(1, 1000), planned: time(1000), speed: 1 };
            assert!(play.track.ahead.begins(&met, by).is_some(), "{number}: nothing is under way yet");
            play.go_to(time(200));
            assert!(play.track.ahead.begins(&met, by).is_none(), "{number}: it stays while its time comes");
            end(&mut play);
            assert!(play.track.ahead.begins(&met, by).is_some(), "{number}: it ended");
        }
    }

    #[test]
    fn a_stretch_that_was_left_is_told_to_the_stage() {
        let play = FakePlay::default();
        let left = Left { entry: id(1), why: LeftWhy::Passed };
        play.stage.leave(&play.track, left);
        assert_eq!(play.stage.left(), [(left, time(0))]);
    }

    #[test]
    fn a_pause_and_a_jump_start_nothing() {
        let mut play = FakePlay::default();
        play.stage.put(&[moment(1, 300), moment(2, 600)]);
        play.told(plays(0, 0), false);
        play.go_to(time(100));
        play.told(PlayTold::Paused, false);
        play.go_to(time(400));
        play.told(plays(500, 400), false);
        play.go_to(time(900));
        assert_eq!(play.stage.started(), [(id(2), time(500))], "the first lies before the jump's end");
    }

    #[test]
    fn a_moment_put_while_the_timeline_plays_is_met() {
        let mut play = FakePlay::default();
        play.told(plays(0, 0), false);
        play.go_to(time(150));
        play.stage.put(&[moment(1, 500)]);
        play.go_to(time(600));
        assert_eq!(play.stage.started(), [(id(1), time(500))]);
    }

    #[test]
    fn one_without_a_free_place_waits_and_says_how_late_it_was() {
        let mut play = FakePlay::default();
        play.stage.put(&[moment(1, 50)]);
        play.stage.refuse(NotStarted::Full);
        play.told(plays(0, 0), false);
        play.go_to(time(60));
        assert_eq!(state(&play, 1), Some((ScriptEntryStateOwned::Waiting, None)));
        play.go_to(time(400));
        assert_eq!(play.stage.started(), [(id(1), time(150))], "at the next look");
        assert_eq!(state(&play, 1).and_then(|(_, late)| late), Some(Millis::new(100)));
    }

    #[test]
    fn what_does_not_start_says_why_and_a_foreign_one_says_nothing() {
        let mut play = FakePlay::default();
        play.stage.put(&[moment(1, 10), moment(2, 20), moment(3, 30)]);
        play.stage.refuse(NotStarted::Skipped(EntrySkipped::Changed));
        play.stage.refuse(NotStarted::Foreign);
        play.stage.refuse(NotStarted::Refused("no worker".to_owned()));
        play.told(plays(0, 0), false);
        play.go_to(time(100));
        assert_eq!(play.stage.started(), []);
        assert_eq!(state(&play, 1), Some((ScriptEntryStateOwned::Skipped(EntrySkipped::Changed), None)));
        assert_eq!(state(&play, 2), None);
        assert!(matches!(state(&play, 3), Some((ScriptEntryStateOwned::Refused { why }, None)) if why.as_str() == "no worker"));
    }

    #[test]
    fn switched_off_nothing_starts_and_switched_on_only_what_comes() {
        let mut play = FakePlay::default();
        play.stage.put(&[moment(1, 100), moment(2, 300)]);
        play.track.switch(false);
        play.told(plays(0, 0), false);
        play.go_to(time(200));
        assert_eq!(play.track.off(), Some(EntriesSwitch::Off));
        play.track.switch(true);
        play.go_to(time(400));
        assert_eq!(play.stage.started(), [(id(2), time(300))]);
    }

    #[test]
    fn a_closed_project_ends_its_task() {
        let mut play = FakePlay::default();
        play.stage.put(&[moment(1, 500)]);
        play.told(plays(0, 0), false);
        play.stage.close();
        play.go_to(time(600));
        assert!(!play.is_followed());
        assert_eq!(play.stage.started(), []);
    }

    /// The demo's tour on a timeline at rest: an entry over each of its stretches, by number.
    fn tour() -> FakePlay {
        let play = FakePlay::default();
        let entry = |(number, stretch): (u64, sw_demo::TourStretch)| {
            let at = |micros: ww_si::Micros<u32>| time(i64::from(micros.get()) / 1_000);
            let place = EntryPlace::Stretch(TimeRange { start: at(stretch.from), end: at(stretch.to) });
            Entry { place, ..moment(number, 0) }
        };
        let entries: Vec<Entry> = (1..).zip(sw_demo::TOUR).map(entry).collect();
        play.stage.put(&entries);
        play
    }

    #[test]
    fn each_part_of_the_demos_tour_starts_and_ends_on_its_time_at_both_speeds() {
        let starts = [(1, 0), (2, 7_500), (3, 17_000), (4, 29_000), (5, 29_000), (6, 42_000)];
        let ends = [(1, 17_000), (2, 11_400), (3, 29_000), (4, 42_000), (5, 42_000), (6, 57_000)];
        for (speed, times) in [(1, 1), (2, 2)] {
            let mut play = tour();
            let PlayTold::Playing(course) = plays(0, 0) else {
                unreachable!("it plays")
            };
            play.told(PlayTold::Playing(PlayCourse { speed, ..course }), false);
            play.go_to(time(60_000 / times));
            assert_eq!(play.stage.started(), starts.map(|(number, at)| (id(number), time(at / times))), "{times}x");
            let left = play.stage.left();
            assert_eq!(left.len(), ends.len(), "{times}x: {left:?}");
            for (number, at) in ends {
                let end = (Left { entry: id(number), why: LeftWhy::Passed }, time(at / times));
                assert!(left.contains(&end), "{times}x: {end:?} in {left:?}");
                assert_eq!(state(&play, number).and_then(|(_, late)| late), Some(Millis::new(0)), "{times}x: entry {number}");
            }
        }
    }

    #[test]
    fn a_jump_within_the_demos_tour_ends_what_it_leaves_and_starts_what_it_meets() {
        let mut play = tour();
        play.told(plays(30_000, 0), false);
        play.go_to(time(1_000));
        play.told(plays(10_000, 1_000), false);
        play.go_to(time(2_000));
        play.told(plays(45_000, 2_000), false);
        play.go_to(time(3_000));
        let started = [
            (id(4), time(0)),
            (id(5), time(0)),
            (id(1), time(1_000)),
            (id(2), time(1_000)),
            (id(6), time(2_000)),
        ];
        assert_eq!(play.stage.started(), started);
        let left = play.stage.left();
        assert_eq!(left.len(), 4, "{left:?}");
        for (number, at) in [(4, 1_000), (5, 1_000), (1, 2_000), (2, 2_000)] {
            let end = (Left { entry: id(number), why: LeftWhy::Jumped }, time(at));
            assert!(left.contains(&end), "{end:?} in {left:?}");
        }
    }
}
