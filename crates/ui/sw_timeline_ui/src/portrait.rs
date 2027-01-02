//! A view drawn for a picture alone, on no screen (AI-33): the lane of a track or the whole timeline over a span, or two
//! series against each other with the playhead at a time. `picture.take` asks the app for it; no view of the person moves, and
//! none is needed.
//! A film of recorded time (PLAT-83) moves the playhead of one from frame to frame.

use crate::lanes_picture::{Lanes, TIMELINE};
use crate::looked::{Looked, On, whole};
use crate::xy::Path;
use sw_api::sw_picture_api::video::SceneOwned;
use sw_api_types::ww_si::Nanos;
use sw_api_types::{SessionTime, TimeRange, TrackId, TrackPair};
use sw_capture::Tick;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::Commands;
use sw_export_ui::{DrawsPicture, PictureOf, Readiness, RenderState};
use sw_linked_ui::exporting::ticks;

/// A view that no window shows, drawn by the code that draws it in one.
pub struct Portrait {
    commands: Commands,
    view: View,
    title: String,
    of: PictureOf,
    /// What moves with the playhead of a film; `None` of a picture.
    film: Option<Film>,
    /// The lanes of cameras whose frames are not to be seen: each is blank.
    blank: Vec<LaneTrack>,
}

/// What the lane of a camera is filled with that is not to be seen.
// spirit-level: allow(ui-colour-literal) a blanked spot of a picture is the same grey in every theme, as in `ve_picture`
const BLANK: egui::Color32 = egui::Color32::from_rgb(110, 110, 118);

/// The time a film shows.
#[derive(Clone, Copy)]
struct Film {
    /// What the playhead moves over.
    span: TimeRange,
    /// The time a view that moves along shows at once.
    follows: Option<Nanos<u64>>,
}

impl Film {
    /// The time the view shows with the playhead `at` a time: it stands in the middle, and less at both ends of the span.
    fn window(self, at: SessionTime) -> TimeRange {
        let (start, end) = (self.span.start.raw(), self.span.end.raw());
        let whole = end.saturating_sub(start);
        let shown = self.follows.map_or(whole, |follows| i64::try_from(follows.get()).unwrap_or(i64::MAX).min(whole));
        // `shown` is at most the span, so the last start is never before the first
        let from = at.raw().saturating_sub(shown / 2).min(end.saturating_sub(shown)).max(start);
        let time = |ns| SessionTime::new(Nanos::new(ns));
        TimeRange { start: time(from), end: time(from.saturating_add(shown)) }
    }
}

/// What it shows.
enum View {
    Lane(Box<Lanes>),
    Xy(Box<Path>),
}

impl Portrait {
    /// The lane of `track` in the session of `commands`, over `span` or from its first run to the end of its last. `ctx` is
    /// a window of the app, whose settings it takes.
    ///
    /// # Errors
    ///
    /// In words, when there is nothing to draw: the lane holds no recording, or `span` has no length.
    pub fn of_lane(ctx: &egui::Context, commands: &Commands, (track, span): (TrackId, Option<TimeRange>)) -> Result<Self, String> {
        let lanes = Lanes::alone(ctx, commands, (track, span))?;
        let span = lanes.span().ok_or("The lane holds no recording yet")?;
        ticks(span).filter(|span| !span.is_instant()).ok_or("The span has no length")?;
        Ok(Self {
            commands: commands.clone(),
            title: lanes.lane_name(),
            view: View::Lane(Box::new(lanes)),
            of: PictureOf { view: 0, span: Some(span), at: None, beside: None },
            film: None,
            blank: Vec::new(),
        })
    }

    /// The lanes of `tracks` in the session of `commands` above each other, all that are not hidden where it names none, over
    /// `span` or all they hold.
    ///
    /// # Errors
    ///
    /// In words, when there is nothing to draw, as of [Self::of_lane].
    pub fn of_timeline(ctx: &egui::Context, commands: &Commands, (tracks, span): (&[TrackId], Option<TimeRange>)) -> Result<Self, String> {
        let lanes = Lanes::every(ctx, commands, (tracks, span))?;
        let span = lanes.span().ok_or("The lanes hold no recording yet")?;
        ticks(span).filter(|span| !span.is_instant()).ok_or("The span has no length")?;
        Ok(Self {
            commands: commands.clone(),
            title: format!("{} timeline", lanes.session_name()),
            view: View::Lane(Box::new(lanes)),
            of: PictureOf { view: TIMELINE, span: Some(span), at: None, beside: None },
            film: None,
            blank: Vec::new(),
        })
    }

    /// The two series of `pair` against each other in the session of `commands`, with the playhead `at` a time, if one is
    /// given. It looks as the last XY view of the pair did.
    ///
    /// # Errors
    ///
    /// In words, when their path cannot be read.
    pub fn of_xy(ctx: &egui::Context, commands: &Commands, (pair, at): (TrackPair, Option<SessionTime>)) -> Result<Self, String> {
        let path = Path::alone(ctx, commands, (pair, at.map(|at| Tick(at.raw()))))?;
        Ok(Self {
            commands: commands.clone(),
            title: format!("{} XY", path.name()),
            view: View::Xy(Box::new(path)),
            of: PictureOf { view: 0, span: None, at: None, beside: None },
            film: None,
            blank: Vec::new(),
        })
    }

    /// The scene of a film: its playhead stands at the start of the span. `ctx` is a window of the app that has drawn once;
    /// its settings are only read, so any thread can call this.
    ///
    /// # Errors
    ///
    /// In words, when there is nothing to draw, as of [Self::of_lane] and [Self::of_xy].
    pub fn of_scene(ctx: &egui::Context, commands: &Commands, scene: &SceneOwned) -> Result<Self, String> {
        let (made, span, follows) = match scene {
            SceneOwned::Lane { picture, follows } => (Self::of_lane(ctx, commands, (picture.track, picture.span))?, picture.span, *follows),
            SceneOwned::Xy { pair, span, .. } => (Self::of_xy(ctx, commands, (*pair, Some(span.start)))?, Some(*span), None),
            SceneOwned::Robot { .. } => return Err("A robot is drawn by the Robot view".to_owned()),
            SceneOwned::Unknown(_) => return Err("A kind of scene this version does not know".to_owned()),
        };
        let span = span.or(made.of.span).ok_or("The film has no span")?;
        ticks(span).filter(|span| !span.is_instant()).ok_or("The span has no length")?;
        let film = Film { span, follows };
        let shown = made.of.span.map(|_| film.window(span.start));
        let of = PictureOf { view: 0, span: shown, at: Some(span.start), beside: None };
        Ok(Self { of, film: Some(film), ..made })
    }

    /// The same, the lanes of cameras blank: whoever gets it may not see frames (CAM-3).
    ///
    /// # Errors
    ///
    /// In words, when the lanes cannot be told apart.
    pub fn without_cameras(self) -> Result<Self, String> {
        let blank = match &self.view {
            View::Lane(lanes) => lanes.cameras()?,
            View::Xy(_) => Vec::new(),
        };
        Ok(Self { blank, ..self })
    }

    /// Moves the playhead, and the view where it follows; the next pass draws it so.
    ///
    /// # Errors
    ///
    /// In words, when the view does not take it.
    pub fn go_to(&mut self, at: SessionTime) -> Result<(), String> {
        self.of.at = Some(at);
        let tick = Tick(at.raw());
        match &mut self.view {
            View::Lane(lanes) => {
                let shown = self.film.map(|film| film.window(at)).or(self.of.span).ok_or("The lane shows no span")?;
                self.of.span = Some(shown);
                lanes.go_to(tick, shown)
            }
            View::Xy(path) => path.go_to(tick),
        }
    }

    /// What the playhead of a film moves over; `None` of a picture.
    pub fn film_span(&self) -> Option<TimeRange> {
        self.film.map(|film| film.span)
    }

    /// Reads the next step of what a film shows; whether all is there and its first frame can be drawn.
    ///
    /// # Errors
    ///
    /// In words, when it cannot be read, or has more samples in the span than a view draws.
    pub fn read_on(&mut self) -> Result<bool, String> {
        match (&mut self.view, self.film) {
            (View::Xy(path), Some(film)) => path.read_for_film(Tick(film.span.end.raw())),
            // a lane reads what it shows as it is drawn
            (View::Lane(_) | View::Xy(_), _) => Ok(true),
        }
    }

    /// The lane heard with it: `other`, or its own; `None` where that is no sound. Two series are heard where both are
    /// channels of one sound.
    pub fn sound(&self, other: Option<TrackId>) -> Option<TrackId> {
        let own = || match &self.view {
            View::Lane(lanes) => Some(lanes.track()),
            View::Xy(path) => path.track(),
        };
        Self::heard(&self.commands, other.or_else(own)?)
    }

    /// The track that is heard of `lane` in the session of `commands`; `None` where it is no sound.
    pub fn heard(commands: &Commands, lane: TrackId) -> Option<TrackId> {
        sw_jobs::spectrogram::sound_of(commands.captures().store(), lane).map(|sound| sound.track)
    }

    /// What it is called: the name on the lane, or the two series.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// What to draw it as.
    pub fn of(&self) -> PictureOf {
        self.of
    }

    /// What the timeline last drawn shows, as text, its rectangles in the picture's points; `None` of an XY view.
    pub fn looked(&self, ctx: &egui::Context) -> Option<Looked> {
        let View::Lane(lanes) = &self.view else { return None };
        let (built, captures) = lanes.drawn()?;
        whole(ctx, &self.commands, On { timeline: &built.timeline, captures, view: &built.view })
    }
}

impl DrawsPicture for Portrait {
    fn begin(&mut self, of: PictureOf) -> Result<(), String> {
        match &mut self.view {
            View::Lane(lanes) => lanes.begin(of),
            View::Xy(path) => path.begin(of),
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &RenderState) -> Readiness {
        let ready = match &mut self.view {
            View::Lane(lanes) => lanes.draw(ui, state),
            View::Xy(path) => path.draw(ui, state),
        };
        if let View::Lane(lanes) = &self.view {
            for body in lanes.bodies(&self.blank, ui.max_rect()) {
                ui.painter().rect_filled(body, 0.0, BLANK);
            }
        }
        ready
    }

    fn failed(&self) -> Option<String> {
        match &self.view {
            View::Lane(lanes) => lanes.failed(),
            View::Xy(path) => path.failed(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Film, Nanos, SessionTime, TimeRange};

    fn range(start: i64, end: i64) -> TimeRange {
        let time = |ns| SessionTime::new(Nanos::new(ns));
        TimeRange { start: time(start), end: time(end) }
    }

    #[test]
    fn the_playhead_stands_in_the_middle_and_less_at_both_ends() {
        let film = Film { span: range(1_000, 2_000), follows: Some(Nanos::new(200)) };
        let window = |at| film.window(SessionTime::new(Nanos::new(at)));
        assert_eq!(window(1_000), range(1_000, 1_200), "at the start");
        assert_eq!(window(1_099), range(1_000, 1_200), "until it reaches the middle");
        assert_eq!(window(1_500), range(1_400, 1_600));
        assert_eq!(window(1_901), range(1_800, 2_000), "the end stands");
        assert_eq!(window(2_000), range(1_800, 2_000));
    }

    #[test]
    fn a_view_that_does_not_follow_shows_the_whole_span_and_stands() {
        for follows in [None, Some(Nanos::new(5_000)), Some(Nanos::new(u64::MAX))] {
            let film = Film { span: range(-500, 500), follows };
            for at in [-500, 0, 499] {
                assert_eq!(film.window(SessionTime::new(Nanos::new(at))), range(-500, 500), "{follows:?} at {at}");
            }
        }
    }
}
