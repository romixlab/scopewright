//! What the view reads: the convention of its track, the time it shows, and the turn the track says there.
//!
//! The turn is read in the frame that shows it, so the model stands where the pointer is. A turn stays until the time or the track
//! changes.

use core::time::Duration;
use eventfull_orientation::path_of;
use sw_api_types::{SessionId, SessionSpan, SessionTime, TrackRef};
use sw_capture::{Captures, Tick};
use sw_commands::Commands;
use sw_data::seen::{Lying, Mark};
use sw_linked_ui::ages::span;
use sw_linked_ui::linked::view_context;
use sw_linked_ui::live::Growth;
use sw_track_reads::NoNumbers;
use sw_turns::{Convention, NoConvention, Stands, TurnAt};
use ww_si::Nanos;

/// How often the playhead is looked at while it moves.
const FRAME: Duration = Duration::from_millis(16);
/// How often the age of a live value is told anew while nothing comes.
const AGES: Duration = Duration::from_millis(100);
/// How long past its time the next value of a live track may take before the last one counts as late: the way from the device.
const LIVE_GRACE: SessionSpan = SessionSpan::new(500_000_000);

/// What a view reads from.
#[derive(Clone, Copy)]
pub(crate) struct Around<'a> {
    pub(crate) commands: &'a Commands,
    pub(crate) captures: &'a Captures,
    pub(crate) project: SessionId,
    pub(crate) track: TrackRef,
}

/// What says which time the view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    /// The pointer over the lane of the track.
    Pointer,
    Playhead,
    /// Nothing else, while the track records: now.
    Live,
}

impl By {
    /// Where that is, in words.
    pub(crate) const fn words(self) -> &'static str {
        match self {
            Self::Pointer => "at the pointer",
            Self::Playhead => "at the playhead",
            Self::Live => "live",
        }
    }
}

/// The time the view shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shown {
    pub(crate) at: SessionTime,
    pub(crate) by: By,
}

impl Shown {
    /// How old what `stands` is at this time.
    pub(crate) fn age(self, stands: &Stands) -> SessionSpan {
        SessionSpan::new(self.at.raw() - stands.since.raw())
    }

    /// How long ago the next value was due; `None` while it is not late.
    pub(crate) fn late_by(self, stands: &Stands) -> Option<SessionSpan> {
        let late = self.at.raw() - stands.due?.raw();
        let grace = if self.by == By::Live { LIVE_GRACE.get() } else { 0 };
        (stands.is_late(self.at) && late > grace).then(|| SessionSpan::new(late))
    }
}

/// What a convention was found from. While it is the same, so is the convention.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Found {
    /// The version of the tracks, and of the looks.
    versions: (u64, u64),
    /// What the project keeps of the track.
    kept: Mark,
}

/// What was read last.
#[derive(Default)]
pub(crate) struct Reading {
    growth: Growth,
    convention: Option<(Found, Result<Convention, NoConvention>)>,
    turn: Option<(SessionTime, Result<TurnAt, String>)>,
}

impl Reading {
    /// Follows the convention and the time of the track of `around` in this frame, and reads the turn there. The time; `None` while
    /// nothing says one.
    pub(crate) fn follow(&mut self, ctx: &egui::Context, around: Around<'_>) -> Option<Shown> {
        let Around { commands, captures, project, track } = around;
        let runs = sw_jobs::runs_over(captures.store(), track.track);
        let is_live = self.growth.follow(ctx, captures, &runs);
        self.find(around);
        let shown = shown(ctx, around, is_live);
        let Some((at, Ok(convention))) = shown.map(|shown| shown.at).zip(self.convention.as_ref().map(|(_, found)| found.as_ref())) else {
            self.turn = None;
            return shown;
        };
        let is_known = self.turn.as_ref().is_some_and(|(known, _)| *known == at) && !self.growth.grew();
        if !is_known {
            let turn = commands.turn_at(project, convention, at);
            self.turn = turn.map(|turn| (at, turn));
        }
        shown
    }

    /// Finds the convention where what it came from changed.
    fn find(&mut self, Around { commands, captures, project, track }: Around<'_>) {
        // a project whose tracks do not read says so itself
        let tracks = captures.lanes().map_or(0, |tracks| tracks.version());
        let found = Found {
            versions: (tracks, commands.looks_revision()),
            kept: Lying::at(captures.store(), &[&path_of(track.track)]).mark,
        };
        if self.convention.as_ref().is_some_and(|(known, _)| *known == found) {
            return;
        }
        self.turn = None;
        self.convention = commands.convention_of(project, track.track).map(|convention| (found, convention));
    }

    /// What the numbers of the track mean; `None` once its project closed.
    pub(crate) fn convention(&self) -> Option<&Result<Convention, NoConvention>> {
        self.convention.as_ref().map(|(_, convention)| convention)
    }

    /// What the track says at the time shown; `None` while there is no such time.
    pub(crate) fn turn(&self) -> Option<&Result<TurnAt, String>> {
        self.turn.as_ref().map(|(_, turn)| turn)
    }
}

/// The time to show: under the pointer while that is over the lane, else the playhead's, else now while the track records, `is_live`.
fn shown(ctx: &egui::Context, Around { commands, captures, project, track }: Around<'_>, is_live: bool) -> Option<Shown> {
    let time = |tick: Tick| SessionTime::new(Nanos::new(tick.0));
    let shared = view_context(ctx, captures.clock().key()).get().1;
    let is_over = sw_timeline_ui::pointed_lane(ctx, project) == Some(track.track);
    if let Some(skim) = shared.skim.as_ref().filter(|_| is_over) {
        return Some(Shown { at: time(skim.at), by: By::Pointer });
    }
    let playing = sw_timeline_ui::playing_now(ctx, project).filter(|playing| playing.speed.times != 0);
    let playhead = shared.playhead();
    if playing.is_some() || playhead.moves {
        ctx.request_repaint_after(FRAME);
    }
    let at = playing.and_then(|playing| playing.at).or_else(|| playhead.at.map(time));
    if let Some(at) = at {
        return Some(Shown { at, by: By::Playhead });
    }
    is_live.then(|| {
        ctx.request_repaint_after(AGES);
        Shown { at: commands.now(), by: By::Live }
    })
}

/// Why there is no value, in words.
pub(crate) const fn why(why: NoNumbers) -> &'static str {
    match why {
        NoNumbers::NoTrack => "no value: no recording has the track",
        NoNumbers::Unreadable => "no value: the track does not read",
        NoNumbers::BeforeFirst => "no value: the first sample comes later",
        NoNumbers::Ended => "no value: the recording ended before",
        NoNumbers::Gap => "gap: samples are missing here",
    }
}

/// How old a value is, in words.
pub(crate) fn old(age: SessionSpan) -> String {
    format!("{} old", span(age))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_orientation::{Pose, Turn};

    const MILLISECOND: i64 = 1_000_000;

    fn time(milliseconds: i64) -> SessionTime {
        SessionTime::new(Nanos::new(milliseconds * MILLISECOND))
    }

    fn stands() -> Stands {
        let turn = Turn { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };
        Stands {
            pose: Pose { turn, off: None },
            numbers: vec![1.0, 0.0, 0.0, 0.0],
            since: time(100),
            due: Some(time(110)),
        }
    }

    #[test]
    fn a_value_is_late_once_the_next_one_was_due() {
        let at = |milliseconds| Shown { at: time(milliseconds), by: By::Playhead };
        assert_eq!(old(at(104).age(&stands())), "4 ms old");
        assert_eq!(at(110).late_by(&stands()), None);
        assert_eq!(at(130).late_by(&stands()), Some(SessionSpan::new(20 * MILLISECOND)));
    }

    #[test]
    fn a_live_value_may_take_its_way() {
        let at = |milliseconds| Shown { at: time(milliseconds), by: By::Live };
        assert_eq!(at(400).late_by(&stands()), None);
        assert!(at(700).late_by(&stands()).is_some());
    }
}
