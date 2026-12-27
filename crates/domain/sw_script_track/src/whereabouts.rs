//! What the script of an entry is told of where it is (SCR-13): what was so as it started, and how the timeline plays now.

use crate::course::Course;
use sw_api_types::{EntryRef, SessionTime};
use sw_script_api::{EntryHere, EntryPlace};

/// How play met an entry, as its script started.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CameFrom {
    pub(crate) entry: EntryRef,
    pub(crate) place: EntryPlace,
    /// When it was to start.
    pub(crate) planned: SessionTime,
    /// When it started.
    pub(crate) started: SessionTime,
    /// How fast play went then.
    pub(crate) speed: i8,
}

/// Where play came to rest.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rest {
    /// The place on the timeline.
    pub(crate) at: SessionTime,
    /// The view's cursor then: another one since is where somebody put it.
    pub(crate) cursor: Option<SessionTime>,
}

impl CameFrom {
    /// What the script is told at `now`: the timeline plays as `course` says, or rests as `rest` does with the view's cursor
    /// at `cursor`.
    pub(crate) fn here(
        &self,
        (course, now): (Option<&Course>, SessionTime),
        (rest, cursor): (Option<Rest>, Option<SessionTime>),
    ) -> EntryHere {
        let rested = || match rest {
            Some(rest) if cursor.is_none() || cursor == rest.cursor => rest.at,
            _ => cursor.unwrap_or(self.start()),
        };
        EntryHere {
            entry: self.entry,
            place: self.place,
            planned: self.planned,
            started: self.started,
            started_speed: self.speed,
            playhead: course.map_or_else(rested, |course| course.at(now)),
            is_playing: course.is_some(),
            speed: course.map_or(0, |course| course.told().speed),
        }
    }

    /// Where the entry begins on the timeline; the start of the clock for a place this version does not know.
    fn start(&self) -> SessionTime {
        match self.place {
            EntryPlace::Moment(at) => at,
            EntryPlace::Stretch(range) | EntryPlace::OnTrack { range, .. } => range.start,
            EntryPlace::Unknown(_) => SessionTime::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::fake::FakePlay;
    use crate::track::Track;
    use crate::{By, Entry, Met};
    use sw_actors::Connection;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_api_types::{ActorId, EntryRef, SessionTime, TimeRange};
    use sw_script_api::{EntryHere, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, ScriptId};
    use sw_view_api::{PlayCourse, PlayTold};
    use ww_si::Nanos;

    /// The actor of the run that the entry started.
    const RUN: ActorId = ActorId(7);

    fn time(at: i64) -> SessionTime {
        SessionTime::new(Nanos::new(at))
    }

    /// A stretch from 100 to 500.
    fn met() -> Met {
        let entry = Entry {
            entry: EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 1 }),
            script: ScriptId(1),
            place: EntryPlace::Stretch(TimeRange { start: time(100), end: time(500) }),
            when: EntryWhen {
                runs: EntryRuns::InPlay,
                ways: EntryWays::Both,
                passes: EntryPasses::Each,
            },
        };
        Met { entry, planned: time(1_000), speed: 2 }
    }

    /// Play from `at` of the timeline at `speed`, told at `when`.
    fn plays(at: i64, when: i64, speed: i8) -> PlayTold {
        PlayTold::Playing(PlayCourse {
            at: time(at),
            when: time(when),
            speed,
            looped: None,
            until: None,
            asked_by: None,
        })
    }

    fn tell(track: &Track, told: PlayTold) {
        let by = By { connection: Connection::LOCAL, is_agents: false };
        let _starts_task = track.told(told, Some(by));
    }

    fn live(here: EntryHere) -> (i64, bool, i8) {
        (here.playhead.raw(), here.is_playing, here.speed)
    }

    #[test]
    fn a_script_is_told_where_the_playhead_is_while_it_plays_and_at_rest() {
        let track = Track::default();
        tell(&track, plays(100, 1_000, 2));
        track.joined(&met(), RUN, time(1_003));
        let here = |now, cursor: Option<i64>| track.here(RUN, time(now), cursor.map(time)).expect("an entry started it");
        assert_eq!(live(here(1_050, None)), (200, true, 2));
        // another speed since: what was so at the start stays
        tell(&track, plays(200, 1_050, -1));
        let now = here(1_060, None);
        assert_eq!((live(now), now.started_speed), ((190, true, -1), 2));
        assert_eq!((now.planned, now.started), (time(1_000), time(1_003)));
        track.rests(time(1_070), Some(time(150)));
        tell(&track, PlayTold::Paused);
        assert_eq!(live(here(9_000, Some(150))), (180, false, 0), "where it came to rest");
        assert_eq!(live(here(9_000, Some(300))), (300, false, 0), "where the person put it since");
        track.rests(time(9_000), Some(time(300)));
        assert_eq!(live(here(9_000, Some(150))), (180, false, 0), "a second pause moves nothing");
        tell(&track, plays(400, 9_100, 1));
        assert_eq!(live(here(9_110, Some(300))), (410, true, 1));
    }

    #[test]
    fn before_any_play_the_playhead_is_the_views_or_at_the_start_of_the_entry() {
        let track = Track::default();
        track.joined(&met(), RUN, time(5));
        let here = |cursor: Option<i64>| track.here(RUN, time(10), cursor.map(time)).expect("an entry started it");
        assert_eq!(live(here(None)), (100, false, 0));
        assert_eq!(live(here(Some(340))), (340, false, 0));
        assert_eq!(track.here(ActorId(8), time(10), None), None, "no entry started this one");
    }

    #[test]
    fn a_play_that_is_followed_answers_the_same() {
        let mut play = FakePlay::default();
        play.stage.put(&[met().entry]);
        play.told(plays(0, 0, 1), false);
        play.go_to(time(250));
        let here = play.track.here(ActorId(1), time(250), None).expect("play started it");
        assert_eq!((live(here), here.started), ((250, true, 1), time(100)));
    }
}
