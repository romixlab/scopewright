//! What each pass of the filmed window showed, and the time of the film.
//!
//! The pixels of a frame come a pass or two after it was drawn, so whether it shows the subject and nothing else is decided
//! by the notes of all those passes together. A doubt costs the frame.

use egui::{Pos2, Rect};
use std::collections::VecDeque;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_picture_api::video::{ClipSpan, Speed};
use sw_timeline_ui::PlayingNow;
use sw_video::Sounds;
use ww_si::units::Frame;
use ww_si::{Count, Index, Nanos};

use super::subject::Spot;
use crate::pictures::floats::Floats;
use crate::videos::camera::Framing;

/// Most passes remembered: a frame older than the oldest of them is left out.
const NOTES_MAX: usize = 512;

/// The longest two passes of a window that draws may lie apart, in seconds: at rest it is looked at once a second.
const STILL_MAX: f64 = 2.5;

/// Most breaks of a film remembered, for what was recorded while it was made.
const RUNS_MAX: usize = 64;

/// How long a word about the playhead stands, in seconds: past it the timeline is gone, and nothing moves.
const WORD_MAX: f64 = 1.0;

/// A second.
const SECOND: f64 = 1e9;

/// A pass of the filmed window as it begins.
#[derive(Clone, Copy)]
pub(super) struct Pass {
    /// Its time on the window's own clock, which a frame of the reel tells too.
    pub(super) at: f64,
    /// The same on the clock of all windows.
    pub(super) common: f64,
    /// The session's time.
    pub(super) session: SessionTime,
    pub(super) pointer: Option<Pos2>,
}

/// Where a film begins again after a break: the time in between is not in it.
#[derive(Clone, Copy)]
struct Run {
    common: f64,
    session: SessionTime,
    film: ClipSpan,
}

/// The time of the film: it goes on while the window draws the subject, and stands else.
struct Clock {
    /// The time between two frames: the first one after a break follows the last one before it so.
    step: Nanos<u64>,
    runs: VecDeque<Run>,
    /// How many there were.
    begun: u64,
    /// The last pass, when it showed the subject.
    last: Option<f64>,
    /// The time of the last pass that did.
    film: Option<ClipSpan>,
}

impl Clock {
    /// The time of the film at `pass`, which showed the subject or not.
    fn pass(&mut self, pass: &Pass, is_shown: bool) -> Option<ClipSpan> {
        if !is_shown {
            self.last = None;
            return None;
        }
        let goes_on = self.last.is_some_and(|last| pass.common - last <= STILL_MAX);
        let run = match self.runs.back() {
            Some(run) if goes_on => *run,
            _ => self.begin(pass),
        };
        // from the start of the run, never from the pass before: no rounding adds up
        let since = ((pass.common - run.common).max(0.0) * SECOND).round() as u64;
        let film = ClipSpan::new(run.film.get().saturating_add(since));
        self.last = Some(pass.common);
        self.film = Some(film);
        Some(film)
    }

    fn begin(&mut self, pass: &Pass) -> Run {
        let film = self.film.map_or(0, |film| film.get().saturating_add(self.step.get()));
        let run = Run {
            common: pass.common,
            session: pass.session,
            film: ClipSpan::new(film),
        };
        if self.runs.len() >= RUNS_MAX {
            self.runs.pop_front();
        }
        self.runs.push_back(run);
        self.begun += 1;
        run
    }

    /// The time of the film at the moment `common`; where it stood last while it stands.
    fn at(&self, common: f64) -> ClipSpan {
        let film = self.film.unwrap_or(ClipSpan::new(0));
        let goes_on = self.last.filter(|last| common - last <= STILL_MAX);
        let since = goes_on.map_or(0.0, |last| (common - last).max(0.0) * SECOND).round() as u64;
        ClipSpan::new(film.get().saturating_add(since))
    }

    /// Counts from `first` on.
    fn begin_at(&mut self, first: ClipSpan) {
        for run in &mut self.runs {
            let before = first.get().saturating_sub(run.film.get());
            run.film = ClipSpan::new(run.film.get().saturating_sub(first.get()));
            run.common += before as f64 / SECOND;
            let before = i64::try_from(before).unwrap_or(i64::MAX);
            run.session = SessionTime::new(Nanos::new(run.session.raw().saturating_add(before)));
        }
        self.film = self.film.map(|film| ClipSpan::new(film.get().saturating_sub(first.get())));
    }

    /// The parts without a break between two moments of the film, each with the session's time at its start.
    fn parts(&self, [from, to]: [ClipSpan; 2]) -> Vec<Part> {
        let ends = self.runs.iter().skip(1).map(|run| run.film).chain([ClipSpan::new(u64::MAX)]);
        let runs = self.runs.iter().zip(ends).map(|(run, end)| Part { from: run.film, to: end, session: run.session });
        runs.filter_map(|run| run.within([from, to])).collect()
    }
}

/// A part of the film that was filmed without a break.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Part {
    pub(super) from: ClipSpan,
    pub(super) to: ClipSpan,
    /// The session's time at `from`.
    pub(super) session: SessionTime,
}

impl Part {
    /// What of it lies between two moments of the film.
    pub(super) fn within(&self, [from, to]: [ClipSpan; 2]) -> Option<Self> {
        let (from, to) = (from.max(self.from), to.min(self.to));
        let since = i64::try_from(from.get().checked_sub(self.from.get())?).ok()?;
        let session = SessionTime::new(Nanos::new(self.session.raw().saturating_add(since)));
        (from < to).then_some(Self { from, to, session })
    }
}

/// What the timelines of the project played in a pass.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Playing {
    pub(super) at: Option<SessionTime>,
    pub(super) speed: Speed,
    pub(super) sounds: Sounds,
}

impl Playing {
    /// What `now` says of the moment `common`.
    fn at(now: PlayingNow, common: f64) -> Self {
        let since = common - now.when;
        if since.abs() > WORD_MAX {
            let speed = Speed { times: 0, ..now.speed };
            return Self { at: now.at, speed, sounds: Sounds::Nothing };
        }
        let moved = since * f64::from(now.speed.times) / f64::from(now.speed.over.max(1));
        let moved = (moved * SECOND).round() as i64;
        let at = now.at.map(|at| SessionTime::new(Nanos::new(at.raw().saturating_add(moved))));
        Self {
            at,
            speed: now.speed,
            sounds: now.without.map_or(Sounds::Nothing, Sounds::AllBut),
        }
    }
}

/// What one pass showed.
struct Note {
    number: Index<Frame, u64>,
    at: f64,
    /// The time of the film; `None` when it did not show the subject.
    film: Option<ClipSpan>,
    spot: Option<Spot>,
    pointer: Option<Pos2>,
    playing: Option<Playing>,
}

/// A frame that shows the subject and nothing else.
pub(super) struct Good {
    pub(super) film: ClipSpan,
    pub(super) framing: Framing,
    pub(super) title: String,
}

/// What the notes say of a frame.
pub(super) enum Judged {
    /// A pass it may show is not noted yet.
    Later,
    /// It may show something else.
    Dropped,
    Good(Box<Good>),
}

/// `more` passes after the first `count`.
fn passes(count: Count<Frame, u64>, more: u64) -> Count<Frame, u64> {
    Count::new(count.get().saturating_add(more))
}

/// The passes of the filmed window.
pub(super) struct Notes {
    ring: VecDeque<Note>,
    /// How many passes were noted.
    count: Count<Frame, u64>,
    /// The pass being drawn, whose tiles are told at its end.
    drawing: Option<Pass>,
    clock: Clock,
}

impl Notes {
    /// Of a film whose frames are at least `step` apart.
    pub(super) fn new(step: Nanos<u64>) -> Self {
        let clock = Clock { step, runs: VecDeque::new(), begun: 0, last: None, film: None };
        Self {
            ring: VecDeque::new(),
            count: Count::new(0),
            drawing: None,
            clock,
        }
    }

    /// The pass `next` begins; the one before it showed the subject at `spot` while `playing` played.
    pub(super) fn pass(&mut self, next: Pass, spot: Option<Spot>, playing: Option<PlayingNow>) {
        if let Some(drawn) = self.drawing.replace(next) {
            self.drew(drawn, spot, playing);
        }
    }

    /// Whether the pass `at` has begun already: egui draws a frame in two passes at times, and the last one is shown.
    pub(super) fn has_begun(&self, at: f64) -> bool {
        self.drawing.is_some_and(|drawing| drawing.at >= at)
    }

    /// The pass `drawn` showed the subject at `spot` while `playing` played.
    pub(super) fn drew(&mut self, drawn: Pass, spot: Option<Spot>, playing: Option<PlayingNow>) {
        self.count = passes(self.count, 1);
        // egui may draw a frame in two passes, and the window shows the second one
        while self.ring.len() >= NOTES_MAX || self.ring.back().is_some_and(|note| note.at >= drawn.at) {
            let full = self.ring.len() >= NOTES_MAX;
            if full {
                self.ring.pop_front()
            } else {
                self.ring.pop_back()
            };
        }
        self.ring.push_back(Note {
            number: Index::new(self.count.get()),
            at: drawn.at,
            film: self.clock.pass(&drawn, spot.is_some()),
            spot,
            pointer: drawn.pointer,
            playing: playing.map(|now| Playing::at(now, drawn.common)),
        });
    }

    /// The film goes on in another window: its passes have another clock.
    pub(super) fn move_on(&mut self) {
        self.ring.clear();
        self.drawing = None;
    }

    /// How many passes were noted.
    pub(super) fn count(&self) -> Count<Frame, u64> {
        self.count
    }

    /// How often the film began or went on after a break, and when it did last.
    pub(super) fn runs(&self) -> (u64, ClipSpan) {
        (self.clock.begun, self.clock.runs.back().map_or(ClipSpan::new(0), |run| run.film))
    }

    /// The film begins at `first`, which is 0 from now on: nobody sees what was before.
    pub(super) fn begin_at(&mut self, first: ClipSpan) {
        let since = |film: ClipSpan| film.get().checked_sub(first.get()).map(ClipSpan::new);
        for note in &mut self.ring {
            note.film = note.film.and_then(since);
        }
        self.clock.begin_at(first);
    }

    /// The time of the film at the last pass that showed the subject.
    pub(super) fn film(&self) -> Option<ClipSpan> {
        self.clock.film
    }

    /// The time of the film at the moment `common` on the clock of all windows.
    pub(super) fn film_at(&self, common: f64) -> ClipSpan {
        self.clock.at(common)
    }

    /// Where the subject was in the last pass; `None` when it was not on screen.
    pub(super) fn spot(&self) -> Option<&Spot> {
        self.ring.back()?.spot.as_ref()
    }

    /// The parts without a break between two moments of the film.
    pub(super) fn parts(&self, span: [ClipSpan; 2]) -> Vec<Part> {
        self.clock.parts(span)
    }

    /// What played in the passes after the first `count` that showed the subject.
    pub(super) fn played(&self, count: Count<Frame, u64>) -> Vec<(ClipSpan, Playing)> {
        let new = self.ring.iter().filter(|note| note.number.get() > count.get());
        new.filter_map(|note| Some((note.film?, note.playing.clone()?))).collect()
    }

    /// What to make of the frame drawn `at`, whose pixels came when `count` passes were noted.
    pub(super) fn judge(&self, at: f64, count: Count<Frame, u64>) -> Judged {
        // the pass that brought the pixels noted the one before it a moment later. One more: a tile counts as shown for a pass
        // after it was drawn last, so only the pass after the frame's own tells whether the frame still had it
        let own = self.ring.iter().find(|note| note.at >= at).map_or(0, |note| note.number.get());
        // whatever the count says: never without the pass after its own
        let last = passes(count, 2).max(Count::new(own.saturating_add(1)));
        if self.count < last {
            return Judged::Later;
        }
        let around: Vec<&Note> = self.ring.iter().filter(|note| note.at >= at && note.number.get() <= last.get()).collect();
        let is_known = self.ring.front().is_some_and(|oldest| oldest.at <= at);
        let good = around.first().filter(|_| is_known).and_then(|first| self.good(first, &around));
        good.map_or(Judged::Dropped, |good| Judged::Good(Box::new(good)))
    }

    /// The frame of the pass `first`, when the subject stayed in all passes `around` it.
    fn good(&self, first: &Note, around: &[&Note]) -> Option<Good> {
        let (film, spot) = (first.film?, first.spot.as_ref()?);
        let (mut grey, mut cameras): (Vec<Rect>, Vec<Rect>) = (Vec::new(), Vec::new());
        let mut floats = Floats::default();
        for note in around {
            let other = note.spot.as_ref().filter(|other| spot.stayed(other))?;
            grey.extend(&other.grey);
            cameras.extend(&other.cameras);
            floats.join(&other.floats);
        }
        // what lay on it a pass before may still be there
        let before = self.ring.iter().rev().find(|note| note.at < first.at).and_then(|note| note.spot.as_ref());
        if let Some(before) = before.filter(|before| before.window == spot.window) {
            grey.extend(&before.grey);
            cameras.extend(&before.cameras);
            floats.join(&before.floats);
        }
        grey.dedup();
        cameras.dedup();
        Some(Good {
            film,
            framing: Framing {
                cut: spot.cut.clone(),
                grey,
                cameras,
                floats,
                pointer: first.pointer,
            },
            title: spot.title.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pictures::develop::Cut;
    use egui::{Context, ViewportId, pos2};
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use sw_across::WindowId;
    use sw_api::sw_api_types::TrackId;
    use ve_picture::{Outline, Tool};

    const STEP: Nanos<u64> = Nanos::new(100_000_000);

    fn pass(at: f64) -> Pass {
        let session = SessionTime::new(Nanos::new((at * SECOND) as i64));
        Pass { at, common: at, session, pointer: None }
    }

    /// The subject `left` points from the edge, with `grey` on it.
    fn spot(left: f32, grey: &[Rect]) -> Option<Spot> {
        let line = [pos2(left, 0.0), pos2(left + 50.0, 50.0)];
        let outline = Outline::new(ViewportId::ROOT, Tool::Rectangle, &line).expect("more than a click");
        Some(Spot {
            window: WindowId::of(&Context::default()),
            cut: Cut::Lasso(outline),
            grey: grey.to_vec(),
            cameras: Vec::new(),
            floats: Floats::default(),
            title: "Tile".to_owned(),
        })
    }

    /// Notes of passes `apart` seconds apart, each showing the spot given for it.
    fn notes(apart: f64, spots: Vec<Option<Spot>>) -> Notes {
        let mut notes = Notes::new(STEP);
        notes.pass(pass(1.0), None, None);
        for (index, spot) in spots.into_iter().enumerate() {
            notes.pass(pass(1.0 + apart * (index + 1) as f64), spot, None);
        }
        notes
    }

    #[test]
    fn a_frame_waits_for_the_note_of_the_pass_after_it() {
        let one = spot(0.0, &[]);
        let notes = notes(0.5, vec![one.clone(), one]);
        assert!(matches!(notes.judge(1.5, Count::new(1)), Judged::Later), "the pass after it is not noted");
        assert!(matches!(notes.judge(1.0, Count::new(0)), Judged::Good(good) if good.film == ClipSpan::new(0)));
        assert!(matches!(notes.judge(0.5, Count::new(0)), Judged::Dropped), "older than the oldest note");
    }

    #[test]
    fn a_subject_that_moved_or_hid_before_its_pixels_came_is_dropped() {
        let stood = spot(0.0, &[]);
        let moved = Spot {
            window: stood.as_ref().expect("a spot").window,
            ..spot(5.0, &[]).expect("a spot")
        };
        let notes = notes(0.5, vec![stood.clone(), stood, Some(moved), None]);
        assert!(matches!(notes.judge(1.0, Count::new(0)), Judged::Good(_)), "it stood");
        assert!(matches!(notes.judge(1.5, Count::new(1)), Judged::Dropped), "it moved in the pass after");
        assert!(matches!(notes.judge(2.0, Count::new(2)), Judged::Dropped), "it hid in the pass after");
    }

    #[test]
    fn a_count_that_is_too_early_makes_no_frame_good_without_the_pass_after_it() {
        let one = spot(0.0, &[]);
        let hides = notes(0.5, vec![one.clone(), one.clone(), one.clone(), None]);
        // the frame at 2.0 with the count of the one before it, as after a picture that was skipped
        assert!(matches!(hides.judge(2.0, Count::new(1)), Judged::Dropped), "the pass after it hid the subject");
        let ends = notes(0.5, vec![one.clone(), one.clone(), one]);
        assert!(matches!(ends.judge(2.0, Count::new(1)), Judged::Later), "the pass after it is not noted");
    }

    #[test]
    fn what_lay_on_it_in_any_pass_is_covered() {
        let over = |left: f32| Rect::from_min_max(pos2(left, 0.0), pos2(left + 1.0, 1.0));
        let first = spot(0.0, &[over(1.0)]).expect("a spot");
        let with = |grey: f32| Some(Spot { grey: vec![over(grey)], ..first.clone() });
        let notes = notes(0.5, vec![with(1.0), with(2.0), with(3.0), with(4.0)]);
        let Judged::Good(good) = notes.judge(1.5, Count::new(1)) else {
            panic!("it stood")
        };
        assert_eq!(good.framing.grey, [over(2.0), over(3.0), over(1.0)], "the passes around it and the one before");
    }

    #[test]
    fn the_time_stands_while_the_subject_is_hidden_or_the_window_draws_nothing() {
        let one = || spot(0.0, &[]);
        let mut notes = notes(0.5, vec![one(), one(), None, None, one(), one()]);
        assert_eq!(notes.film(), Some(ClipSpan::new(1_100_000_000)), "half a second, a step, half a second");
        assert_eq!(notes.runs(), (2, ClipSpan::new(600_000_000)));
        // the pass at 4.0 is noted by the one after it, which came 26 s later
        notes.pass(pass(30.0), one(), None);
        notes.pass(pass(30.5), one(), None);
        assert_eq!(notes.film(), Some(ClipSpan::new(1_700_000_000)), "nothing was drawn between");
        let parts = notes.parts([ClipSpan::new(400_000_000), ClipSpan::new(700_000_000)]);
        let session = |nanos| SessionTime::new(Nanos::new(nanos));
        assert_eq!(
            parts,
            [
                Part {
                    from: ClipSpan::new(400_000_000),
                    to: ClipSpan::new(600_000_000),
                    session: session(1_400_000_000)
                },
                Part {
                    from: ClipSpan::new(600_000_000),
                    to: ClipSpan::new(700_000_000),
                    session: session(3_000_000_000)
                },
            ]
        );
    }

    #[test]
    fn a_click_between_two_passes_has_its_own_time_unless_the_film_stands() {
        let one = || spot(0.0, &[]);
        let shown = notes(0.5, vec![one(), one()]);
        assert_eq!(shown.film_at(1.75), ClipSpan::new(750_000_000), "a quarter of a second after the last pass");
        assert_eq!(shown.film_at(9.0), ClipSpan::new(500_000_000), "nothing was drawn for long");
        let hidden = notes(0.5, vec![one(), one(), None]);
        assert_eq!(hidden.film_at(2.25), ClipSpan::new(500_000_000), "it is hidden");
    }

    #[test]
    fn a_film_begins_at_its_first_good_frame() {
        let one = spot(0.0, &[]);
        let mut notes = notes(0.5, vec![one.clone(), one.clone(), one]);
        notes.begin_at(ClipSpan::new(500_000_000));
        assert_eq!(notes.film(), Some(ClipSpan::new(500_000_000)));
        assert!(matches!(notes.judge(1.0, Count::new(0)), Judged::Dropped), "before the first one");
        assert!(matches!(notes.judge(1.5, Count::new(1)), Judged::Good(good) if good.film == ClipSpan::new(0)));
        let parts = notes.parts([ClipSpan::new(0), ClipSpan::new(1)]);
        assert_eq!(parts.first().map(|part| part.session), Some(SessionTime::new(Nanos::new(1_500_000_000))));
    }

    #[test]
    fn the_playhead_is_told_for_the_moment_of_the_pass() {
        let now = PlayingNow {
            when: 5.0,
            at: Some(SessionTime::new(Nanos::new(1_000_000_000))),
            speed: Speed { times: 2, over: 1 },
            without: Some(Arc::new(BTreeSet::from([TrackId(1)]))),
        };
        let playing = Playing::at(now.clone(), 5.25);
        assert_eq!(playing.sounds, Sounds::AllBut(Arc::new(BTreeSet::from([TrackId(1)]))), "all but the one left out");
        assert_eq!(playing.at, Some(SessionTime::new(Nanos::new(1_500_000_000))));
        let late = Playing::at(now.clone(), 9.0);
        assert_eq!((late.at, late.speed.times, late.sounds), (now.at, 0, Sounds::Nothing), "its timeline is gone");
    }
}
