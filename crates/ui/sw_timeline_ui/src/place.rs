//! Where a timeline tile stands in each project it showed: its window, playhead and lane scroll. A tile shows the
//! project in front, so it comes back to a project where the person left it there, in the same run of the app or, with
//! the layout that keeps the tile, in a later one. The times are kept in UTC: each run of the app counts a session's
//! time from another zero.

use crate::drawn::Drawn;
use eventfull_time::{AxisAnchor, FloatSecs, Rounding};
use eventfull_view::Window;
use serde::{Deserialize, Serialize};
use sw_api_types::SessionId;
use sw_api_types::ww_si::{Nanos, Secs};
use sw_capture::{Captures, Tick};

/// The most projects a tile keeps a place in; the one shown longest ago goes first.
const PLACES_MAX: usize = 32;

/// The project a timeline draws, as its places tell it from the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Home {
    session: SessionId,
    /// The project's id in its file, which stays over runs of the app; a save under a new name gives another.
    project: [u8; 16],
    /// Where the session's time 0 is in UTC.
    zero: Tick,
}

impl Home {
    /// The project of `session`, whose store `captures` holds.
    pub(crate) fn of(session: SessionId, captures: &Captures) -> Self {
        Self {
            session,
            project: captures.store().project().id().0,
            zero: captures.session().wall_zero(),
        }
    }
}

/// Where a timeline stands in one project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Place {
    project: [u8; 16],
    /// Transient: the session the project is open in, which stays through a save under a new name.
    #[serde(skip)]
    session: Option<SessionId>,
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

/// Where a timeline tile stands in each project it showed, the last one shown at the end.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Places(Vec<Place>);

impl Places {
    /// The place kept in the project `home`.
    fn of(&self, home: Home) -> Option<&Place> {
        let open = self.0.iter().find(|place| place.session == Some(home.session));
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
        let last = self.0.last().filter(|last| last.session == Some(home.session));
        if last.is_some() && last == place.as_ref() {
            return;
        }
        self.0.retain(|kept| kept.session != Some(home.session) && kept.project != home.project);
        self.0.extend(place);
        let over = self.0.len().saturating_sub(PLACES_MAX);
        self.0.drain(..over);
    }

    /// Puts `drawn`, new, where this tile stood in its project; whether it stood anywhere.
    ///
    /// # Errors
    ///
    /// The window could not move there.
    pub(crate) fn put(&self, drawn: &mut Drawn) -> Result<bool, String> {
        let Some(place) = self.of(drawn.home) else { return Ok(false) };
        let on_session = |utc: Nanos<i64>| utc.get().checked_sub(drawn.home.zero.0).map(Tick);
        let Some(start) = on_session(place.start) else { return Ok(false) };
        let anchor = AxisAnchor::new(drawn.view.clock().key(), start);
        let span: Option<Secs<f64>> = place.span.to_rounded(Rounding::NearestEven);
        let Some(span) = span else { return Ok(false) };
        let span = FloatSecs::of(span.get());
        let window = Window::new(anchor, FloatSecs::of(0.0), span).map_err(|e| e.to_string())?;
        drawn.view.set_window(window).map_err(|e| e.to_string())?;
        drawn.view.set_cursor(place.playhead.and_then(on_session));
        drawn.timeline.set_lane_scroll(place.lanes_px);
        Ok(true)
    }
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
        session: Some(home.session),
        start: utc(start)?,
        span: span.max(Nanos::new(1)),
        playhead: view.cursor().and_then(utc),
        lanes_px: drawn.timeline.lane_scroll(),
    })
}
