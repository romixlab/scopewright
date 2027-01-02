//! What plays now, for a film of the app (PLAT-82): its playhead and what sounds.
//!
//! Each timeline tells it once a frame, drawn or not, beside where its transport stands.

use egui::Context;
use eventfull_timeline::active::TimelineId;
use eventfull_view::{Speed, ViewState};
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_across::{Across, time};
use sw_api::sw_picture_api::video;
use sw_api_types::ww_si::Nanos;
use sw_api_types::{SessionId, SessionTime, TrackId};

/// Most timelines whose word is kept; the one that spoke longest ago goes first.
const TOLD_MAX: usize = 32;

/// How long a timeline counts as playing after its last word, in seconds of [time]: a closed one says no more.
const PLAYS_FOR: f64 = 1.0;

/// What plays in a project, as its timeline was last drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayingNow {
    /// The time of that frame, by [sw_across::time].
    pub when: f64,
    /// The playhead; `None` while it is nowhere.
    pub at: Option<SessionTime>,
    /// How it moves, 0 times while it stands.
    pub speed: video::Speed,
    /// The tracks left out of the sound that plays; `None` while none does.
    pub without: Option<Arc<BTreeSet<TrackId>>>,
}

impl PlayingNow {
    /// Whether its playhead moved in a frame shortly before `now`.
    fn plays(&self, now: f64) -> bool {
        self.speed.times != 0 && now - self.when <= PLAYS_FOR
    }
}

/// The word of one timeline.
struct Word {
    timeline: TimelineId,
    project: SessionId,
    now: PlayingNow,
}

/// The last word of each timeline of the app, in whichever window.
#[derive(Default)]
struct Told(Vec<Word>);

impl Told {
    fn add(&mut self, word: Word) {
        self.0.retain(|told| told.timeline != word.timeline);
        if self.0.len() >= TOLD_MAX {
            self.0.remove(0);
        }
        self.0.push(word);
    }

    /// What plays in `project`: one timeline of the app at most, else the one drawn last.
    fn of(&self, project: SessionId, now: f64) -> Option<PlayingNow> {
        let mut words = self.0.iter().rev().filter(|told| told.project == project).map(|told| &told.now);
        let last = words.clone().next();
        words.find(|word| word.plays(now)).or(last).cloned()
    }
}

/// `speed` as a film tells it.
fn of_film(speed: Option<Speed>) -> video::Speed {
    let stands = video::Speed { times: 0, over: 1 };
    let Some(speed) = speed else { return stands };
    let (times, over) = speed.ratio().parts();
    let (Ok(times), Ok(over)) = (i16::try_from(times), u16::try_from(over)) else {
        // no film has as many frames that it moved in
        return stands;
    };
    let times = if speed.is_reverse() { -times } else { times };
    video::Speed { times, over }
}

/// Tells what the timeline `timeline` of `project` plays: `view` as this frame shows it, and the tracks
/// left out of what sounds; none while nothing does.
pub(crate) fn tell(ctx: &Context, timeline: TimelineId, (project, view, without): (SessionId, &ViewState, Option<Arc<BTreeSet<TrackId>>>)) {
    let now = PlayingNow {
        when: time(ctx),
        at: view.cursor().map(|tick| SessionTime::new(Nanos::new(tick.0))),
        speed: of_film(view.transport().playing()),
        without,
    };
    Across::of(ctx).with(|told: &mut Told| told.add(Word { timeline, project, now }));
}

/// What plays in `project` now, in whichever window; `None` before one of its timelines had a frame.
pub fn playing_now(ctx: &Context, project: SessionId) -> Option<PlayingNow> {
    let now = time(ctx);
    Across::of(ctx).with(|told: &mut Told| told.of(project, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(timeline: TimelineId, project: u32, (when, times): (f64, i16)) -> Word {
        let now = PlayingNow {
            when,
            at: None,
            speed: video::Speed { times, over: 1 },
            without: None,
        };
        Word { timeline, project: SessionId(project), now }
    }

    #[test]
    fn the_one_that_plays_counts_until_it_says_no_more() {
        let mut told = Told::default();
        let (plays, stands) = (TimelineId::new(), TimelineId::new());
        told.add(word(plays, 1, (5.0, 2)));
        told.add(word(stands, 1, (5.1, 0)));
        assert_eq!(told.of(SessionId(1), 5.2).map(|now| now.speed.times), Some(2), "the other is drawn later");
        assert_eq!(told.of(SessionId(1), 9.0).map(|now| now.speed.times), Some(0), "its tile closed");
        assert_eq!(told.of(SessionId(2), 5.2), None, "another project");
        told.add(word(plays, 2, (5.3, 2)));
        assert_eq!(told.of(SessionId(1), 5.3).map(|now| now.speed.times), Some(0), "it shows another project now");
    }

    #[test]
    fn no_more_than_the_limit_are_kept() {
        let mut told = Told::default();
        for _ in 0..TOLD_MAX + 5 {
            told.add(word(TimelineId::new(), 1, (0.0, 0)));
        }
        assert_eq!(told.0.len(), TOLD_MAX);
    }
}
