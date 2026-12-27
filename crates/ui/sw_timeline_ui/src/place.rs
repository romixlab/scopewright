//! Where a timeline tile stands in each project it showed: its window, playhead and lane scroll. A tile shows the
//! project in front, so it comes back to an open project where the person left it there, also after a move to another
//! window. A project opened from its file shows all of its recordings, with the playhead and the lane scroll its layout
//! keeps. The times are kept in UTC: each run of the app counts a session's time from another zero.

use crate::drawn::Drawn;
use crate::glide;
use core::time::Duration;
use eventfull_time::{AxisAnchor, FloatSecs, Rounding};
use eventfull_view::Window;
use serde::{Deserialize, Serialize};
use sw_api_types::ww_si::{Nanos, Secs};
use sw_api_types::{SessionTime, TimeRange};
use sw_capture::{Captures, ClockKey, Tick, TickSpan};

/// The most projects a tile keeps a place in; the one shown longest ago goes first.
const PLACES_MAX: usize = 32;

/// The span of session time `range` of the view's clock stands for: one tick a nanosecond from the session's zero.
/// `None` for an instant.
pub(crate) fn session_span(range: TickSpan) -> Option<TimeRange> {
    let at = |tick: Tick| SessionTime::new(Nanos::new(tick.0));
    TimeRange::new(at(range.start()), at(range.end())).ok()
}

/// The project a timeline draws, as its places tell it from the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Home {
    /// The clock of its session, new at each open of the project; it stays through a save under a new name.
    clock: ClockKey,
    /// The project's id in its file, which stays over runs of the app; a save under a new name gives another.
    project: [u8; 16],
    /// Where the session's time 0 is in UTC.
    zero: Tick,
}

impl Home {
    /// The project whose store `captures` holds.
    pub(crate) fn of(captures: &Captures) -> Self {
        Self {
            clock: captures.session().key(),
            project: captures.store().project().id().0,
            zero: captures.session().wall_zero(),
        }
    }
}

/// Where a timeline stands in one project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Place {
    project: [u8; 16],
    /// The key of the session's clock the project was open on. A project opened again has another, so its window is not
    /// taken; a tile laid out in another window of the same run finds its own.
    #[serde(default)]
    clock: Option<u64>,
    /// The start of the window, UTC since the Unix epoch.
    start: Nanos<i64>,
    /// How much time the window shows.
    span: Nanos<u64>,
    /// The playhead, UTC since the Unix epoch.
    #[serde(default)]
    playhead: Option<Nanos<i64>>,
    /// How far the lanes are scrolled, in points.
    #[serde(default)]
    lanes_px: f32,
}

/// What of the place kept a new timeline takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Put {
    /// All of it.
    Place,
    /// All but the playhead: a layout was loaded, and the playhead is the session's.
    AtPlayhead,
    /// The zoom and the lane scroll: it goes on with the view of the timeline before it.
    Zoom,
}

/// Where a timeline tile stands in each project it showed, the last one shown at the end.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Places(Vec<Place>);

impl Place {
    /// Whether it was kept since the project `home` was opened.
    fn is_of(&self, home: Home) -> bool {
        self.clock == Some(home.clock.0)
    }
}

impl Places {
    /// The place kept in the project `home`.
    fn of(&self, home: Home) -> Option<&Place> {
        let open = self.0.iter().find(|place| place.is_of(home));
        open.or_else(|| self.0.iter().find(|place| place.project == home.project))
    }

    /// Keeps where `drawn` stands. One that follows a recording stands nowhere of its own: it comes back to the live
    /// edge.
    pub(crate) fn keep(&mut self, drawn: &Drawn, records: bool) {
        let home = drawn.home;
        let place = if records && drawn.view.transport().holds() {
            None
        } else {
            place_of(drawn)
        };
        let last = self.0.last().filter(|last| last.is_of(home));
        if last.is_some() && last == place.as_ref() {
            return;
        }
        self.0.retain(|kept| !kept.is_of(home) && kept.project != home.project);
        self.0.extend(place);
        let over = self.0.len().saturating_sub(PLACES_MAX);
        self.0.drain(..over);
    }

    /// Puts `drawn`, new, where this tile stood in its project; whether it took the window kept there. One kept before
    /// the project was opened gives the playhead and the lane scroll alone: the window then shows all of `recorded`, the
    /// span of its recordings, also beside a timeline zoomed in since. Without it the view keeps the window it has. The
    /// playhead stays where it is unless `what` is all of the place.
    ///
    /// # Errors
    ///
    /// The window could not move there.
    pub(crate) fn put(&self, drawn: &mut Drawn, recorded: Option<(SessionTime, SessionTime)>, what: Put) -> Result<bool, String> {
        let Some(place) = self.of(drawn.home) else { return Ok(false) };
        let own = if place.is_of(drawn.home) { window_of(place, drawn)? } else { None };
        if let Some(window) = own {
            drawn.view.set_window(window).map_err(|e| e.to_string())?;
        } else {
            glide::fit(&mut drawn.view, recorded)?;
        }
        if what == Put::Place {
            drawn.view.set_cursor(place.playhead.and_then(|utc| on_session(utc, drawn.home)));
        }
        drawn.timeline.set_lane_scroll(place.lanes_px);
        Ok(own.is_some())
    }

    /// Gives `drawn`, which goes on with the view of another timeline, the zoom and the lane scroll kept in its project.
    /// The window goes to the one kept, unless it follows the playhead or a recording.
    ///
    /// # Errors
    ///
    /// The window could not move there.
    pub(crate) fn zoom(&self, drawn: &mut Drawn) -> Result<(), String> {
        let Some(place) = self.of(drawn.home) else { return Ok(()) };
        drawn.timeline.set_lane_scroll(place.lanes_px);
        let own = if place.is_of(drawn.home) { window_of(place, drawn)? } else { None };
        let Some(window) = own else { return Ok(()) };
        drawn.view.set_glide_length(Duration::ZERO);
        let went = if !drawn.view.transport().holds() {
            drawn.view.set_window(window)
        } else if drawn.view.shows_span(window.span()) {
            drawn.view.set_span(window.span())
        } else {
            Ok(())
        };
        went.map_err(|e| e.to_string())
    }
}

/// `utc` in the time of `home`'s session; `None` past what a tick counts.
fn on_session(utc: Nanos<i64>, home: Home) -> Option<Tick> {
    utc.get().checked_sub(home.zero.0).map(Tick)
}

/// The window `place` keeps, on the clock of `drawn`; `None` past what a tick counts.
fn window_of(place: &Place, drawn: &Drawn) -> Result<Option<Window>, String> {
    let span: Option<Secs<f64>> = place.span.to_rounded(Rounding::NearestEven);
    let (Some(start), Some(span)) = (on_session(place.start, drawn.home), span) else {
        return Ok(None);
    };
    let anchor = AxisAnchor::new(drawn.view.clock().key(), start);
    Window::new(anchor, FloatSecs::of(0.0), FloatSecs::of(span.get()))
        .map(Some)
        .map_err(|e| e.to_string())
}

/// Where `drawn` stands in its project; `None` where its window is past what a tick counts.
fn place_of(drawn: &Drawn) -> Option<Place> {
    let (home, view) = (drawn.home, &drawn.view);
    let window = view.window();
    let start = window.tick_at(view.clock(), window.start(), Rounding::NearestEven).ok()?;
    let utc = |tick: Tick| tick.0.checked_add(home.zero.0).map(Nanos::new);
    let span: Nanos<u64> = window.span().to_rounded(Rounding::NearestEven)?;
    Some(Place {
        project: home.project,
        clock: Some(home.clock.0),
        start: utc(start)?,
        span: span.max(Nanos::new(1)),
        playhead: view.cursor().and_then(utc),
        lanes_px: drawn.timeline.lane_scroll(),
    })
}
