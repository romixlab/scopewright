//! A view drawn for a picture alone, on no screen (AI-33): the lane of a track over a span, or two series against each
//! other with the playhead at a time. `picture.take` asks the app for it; no view of the person moves, and none is needed.

use crate::exporting::ticks;
use crate::lanes_picture::Lanes;
use crate::looked::{Looked, On, whole};
use crate::xy::Path;
use sw_api_types::{SessionTime, TimeRange, TrackId, TrackPair};
use sw_capture::Tick;
use sw_commands::Commands;
use sw_export_ui::{DrawsPicture, PictureOf, Readiness, RenderState};

/// A view that no window shows, drawn by the code that draws it in one.
pub struct Portrait {
    commands: Commands,
    view: View,
    title: String,
    of: PictureOf,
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
            of: PictureOf { view: 0, span: Some(span) },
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
            of: PictureOf { view: 0, span: None },
        })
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
        match &mut self.view {
            View::Lane(lanes) => lanes.draw(ui, state),
            View::Xy(path) => path.draw(ui, state),
        }
    }

    fn failed(&self) -> Option<String> {
        match &self.view {
            View::Lane(lanes) => lanes.failed(),
            View::Xy(path) => path.failed(),
        }
    }
}
