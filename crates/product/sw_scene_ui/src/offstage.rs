//! What a picture or a film of recorded time shows, whichever crate draws it: a lane, the timeline, an XY view, or a robot
//! (AI-33, PLAT-83, FILE-36).
#![cfg(not(target_arch = "wasm32"))]

use egui::{Rect, Ui};
use sw_api::sw_api_types::{SessionTime, TimeRange, TrackId};
use sw_api::sw_picture_api::PictureTheme;
use sw_api::sw_picture_api::video::SceneOwned;
use sw_commands::{Commands, Framed};
use sw_export_ui::{DrawsPicture, PictureOf, Readiness, RenderState};
use sw_poses_ui::RobotPortrait;
use sw_timeline_ui::{Looked, Portrait};

/// The colours asked for as egui has them; `None` takes those of the window.
pub(crate) fn theme_of(asked: Option<PictureTheme>) -> Option<egui::Theme> {
    match asked? {
        PictureTheme::Light => Some(egui::Theme::Light),
        PictureTheme::Dark => Some(egui::Theme::Dark),
        PictureTheme::Unknown(_) => None,
    }
}

/// A view drawn off screen.
pub(crate) enum Offstage {
    /// A lane, the timeline or an XY view.
    Lanes(Box<Portrait>),
    /// A robot, with a lane below it or without.
    Robot(Box<RobotPortrait>),
}

impl Offstage {
    /// The view of a picture that is `framed`; `None` for one that is on screen.
    ///
    /// # Errors
    ///
    /// In words, when there is nothing to draw.
    pub(crate) fn of(ctx: &egui::Context, commands: &Commands, framed: &Framed) -> Option<Result<Self, String>> {
        let lanes = match framed {
            Framed::Lane(lane) => Portrait::of_lane(ctx, commands, (lane.track, lane.span)),
            Framed::Timeline(timeline) => Portrait::of_timeline(ctx, commands, (&timeline.tracks, timeline.span)),
            Framed::Xy(xy) => Portrait::of_xy(ctx, commands, (xy.pair, xy.at)),
            Framed::Robot(robot) => {
                let robot = RobotPortrait::new(ctx, commands, (&robot.set, robot.at));
                return Some(Ok(Self::Robot(Box::new(robot))));
            }
            Framed::Track(_) | Framed::Tile { .. } | Framed::Window => return None,
        };
        Some(lanes.map(|lanes| Self::Lanes(Box::new(lanes))))
    }

    /// The scene of a film, its playhead at the start of the span.
    ///
    /// # Errors
    ///
    /// In words, when there is nothing to draw.
    pub(crate) fn of_scene(ctx: &egui::Context, commands: &Commands, scene: &SceneOwned) -> Result<Self, String> {
        match RobotPortrait::of_scene(ctx, commands, scene) {
            Some(robot) => robot.map(|robot| Self::Robot(Box::new(robot))),
            None => Portrait::of_scene(ctx, commands, scene).map(|lanes| Self::Lanes(Box::new(lanes))),
        }
    }

    /// The same, the lanes of cameras blank (CAM-3).
    ///
    /// # Errors
    ///
    /// In words, when the lanes cannot be told apart.
    pub(crate) fn without_cameras(self) -> Result<Self, String> {
        Ok(match self {
            Self::Lanes(lanes) => Self::Lanes(Box::new(lanes.without_cameras()?)),
            Self::Robot(robot) => Self::Robot(Box::new(robot.without_cameras()?)),
        })
    }

    /// Moves the playhead.
    pub(crate) fn go_to(&mut self, at: SessionTime) -> Result<(), String> {
        match self {
            Self::Lanes(lanes) => lanes.go_to(at),
            Self::Robot(robot) => robot.go_to(at),
        }
    }

    /// What the playhead of a film moves over; `None` of a picture.
    pub(crate) fn film_span(&self) -> Option<TimeRange> {
        match self {
            Self::Lanes(lanes) => lanes.film_span(),
            Self::Robot(robot) => robot.film_span(),
        }
    }

    /// Reads the next step of what a film shows; whether its first frame can be drawn.
    pub(crate) fn read_on(&mut self) -> Result<bool, String> {
        match self {
            Self::Lanes(lanes) => lanes.read_on(),
            Self::Robot(robot) => robot.read_on(),
        }
    }

    /// Whether [Self::read_on] looks at a read of another thread, so that the next look can wait a moment.
    pub(crate) const fn waits(&self) -> bool {
        matches!(self, Self::Robot(_))
    }

    /// The lane heard with it: `other`, or its own.
    pub(crate) fn sound(&self, other: Option<TrackId>) -> Option<TrackId> {
        match self {
            Self::Lanes(lanes) => lanes.sound(other),
            Self::Robot(robot) => robot.sound(other),
        }
    }

    /// What it is called.
    pub(crate) fn title(&self) -> &str {
        match self {
            Self::Lanes(lanes) => lanes.title(),
            Self::Robot(robot) => robot.title(),
        }
    }

    /// What to draw it as.
    pub(crate) fn picture(&self) -> PictureOf {
        match self {
            Self::Lanes(lanes) => lanes.of(),
            Self::Robot(robot) => robot.of(),
        }
    }

    /// What its timeline shows, as text.
    pub(crate) fn looked(&self, ctx: &egui::Context) -> Option<Looked> {
        match self {
            Self::Lanes(lanes) => lanes.looked(ctx),
            Self::Robot(robot) => robot.looked(ctx),
        }
    }

    /// The joints of a robot as they were drawn, each with its value, and where the robot is.
    pub(crate) fn joints(&self) -> Option<(Vec<(String, String)>, Rect)> {
        match self {
            Self::Lanes(_) => None,
            Self::Robot(robot) => robot.joints(),
        }
    }
}

impl DrawsPicture for Offstage {
    fn begin(&mut self, of: PictureOf) -> Result<(), String> {
        match self {
            Self::Lanes(lanes) => lanes.begin(of),
            Self::Robot(robot) => robot.begin(of),
        }
    }

    fn draw(&mut self, ui: &mut Ui, state: &RenderState) -> Readiness {
        match self {
            Self::Lanes(lanes) => lanes.draw(ui, state),
            Self::Robot(robot) => robot.draw(ui, state),
        }
    }

    fn failed(&self) -> Option<String> {
        match self {
            Self::Lanes(lanes) => lanes.failed(),
            Self::Robot(robot) => robot.failed(),
        }
    }
}
