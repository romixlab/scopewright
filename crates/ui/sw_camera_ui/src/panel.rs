//! A frame of the view: the picture, what is said of the frame, and the buttons under it.

use crate::keys;
use crate::model::{Go, Head, Model, why_not};
use crate::place::{NO_FRAME, Place};
use egui::{KeyboardShortcut, Ui, vec2};
use sw_api_types::{SessionTime, TrackRef};
use sw_camera_api::{CameraFrame, FrameStep};
use sw_commands::Commands;
use sw_panels::{Api, clock};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::Nanos;

/// The least height of the place of the picture, in points.
const PLACE_LEAST: f32 = 40.0;
/// How high what stands under the picture is before it was drawn once, in points.
const UNDER: f32 = 70.0;
/// How exact the time of a frame is.
const DELAY: &str = "The light was seen a little earlier. The delay of this camera is not measured.";

/// The view on one camera.
pub(crate) struct CameraPanel {
    commands: Commands,
    model: Model,
    place: Place,
    under: Under,
}

/// The room kept for what stands under the picture, in points.
struct Under {
    /// What it is kept for: the width of the view.
    width: f32,
    height: f32,
    /// The most that the words of a frame or of a gap took at this width.
    words: f32,
}

impl Under {
    /// Keeps room for what took `height` at `width`, a failure among it with `has_failure`; whether the room changed.
    ///
    /// The room stays as high as the words were once, so the buttons keep their place from a frame to a gap and back.
    fn took(&mut self, (width, height): (f32, f32), has_failure: bool) -> bool {
        if (width - self.width).abs() > 0.5 {
            (self.width, self.words) = (width, 0.0);
        }
        if !has_failure {
            self.words = self.words.max(height);
        }
        let before = core::mem::replace(&mut self.height, self.words.max(height));
        (self.height - before).abs() > 0.5
    }
}

impl CameraPanel {
    /// The view on the camera `track`, read through the `api` and the `commands` of its window.
    pub(crate) fn new((api, commands): (Api, Commands), track: TrackRef) -> Self {
        let model = Model::new(api, commands.focused(), track);
        let under = Under { width: 0.0, height: UNDER, words: 0.0 };
        Self { commands, model, place: Place::default(), under }
    }

    /// The view is in another window now.
    pub(crate) fn moved(&mut self) {
        self.place.forget();
    }

    /// The number of the frame it shows.
    pub(crate) fn number(&self) -> Option<u64> {
        let frame = self.model.seen()?.frame?;
        Some(frame.number.get())
    }

    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        let head = self.model.follow(ui.ctx(), &self.commands);
        if let Some(way) = keys::step(ui)
            && why_not(Go::Step(way), head, self.model.seen()).is_none()
        {
            self.model.go(Go::Step(way));
        }
        let gap = ui.spacing().item_spacing.y;
        let width = ui.available_width();
        let room = vec2(width, (ui.available_height() - self.under.height - gap).max(PLACE_LEAST));
        // without a playhead the frame read last is of no time shown
        let frame = head.and(self.model.seen()).and_then(|seen| seen.frame);
        let is_read = head.is_none() || self.model.seen().is_some();
        if is_read {
            let source = self.commands.camera_pictures();
            self.place.ui(ui, room, (source, self.model.track(), frame.as_ref()));
        } else {
            ui.allocate_space(room);
        }
        let under = ui.vertical(|ui| self.under(ui, head, frame.as_ref())).response.rect.height();
        if self.under.took((width, under), self.model.failure().is_some()) {
            // drawn anew before it shows: a button that jumped would lose the click on it
            ui.ctx().request_discard("the room under the picture changed");
        }
    }

    /// What stands under the picture: the frame in words and the buttons.
    fn under(&mut self, ui: &mut Ui, head: Option<Head>, frame: Option<&CameraFrame>) {
        ui.horizontal_wrapped(|ui| {
            for (go, label, about, key) in BUTTONS {
                let why = why_not(go, head, self.model.seen());
                let key = key.map(|key| ui.ctx().format_shortcut(&key)).unwrap_or_default();
                if ui.add(ActionButton::new(label, about).key(key).disabled_because(why)).clicked() {
                    self.model.go(go);
                }
            }
        });
        match (frame, head) {
            (Some(frame), _) => self.told(ui, frame),
            (None, None) => {
                ui.muted_label("The playhead is nowhere: click the ruler of the timeline to put it there.");
            }
            (None, Some(_)) if self.model.seen().is_some() => {
                Tip::new(NO_FRAME).text(GAP).show(ui.muted_label("The camera has no frame at the playhead."));
            }
            (None, Some(_)) if self.model.failure().is_none() => {
                ui.muted_label("Reading the frames.");
            }
            (None, Some(_)) => {}
        }
        if let Some(why) = self.model.failure() {
            ve_theme::props::notice(ui, Tone::Crit, why);
        }
    }

    /// The number of `frame`, its time and how exact that is.
    fn told(&self, ui: &mut Ui, frame: &CameraFrame) {
        ui.horizontal_wrapped(|ui| {
            let number = format!("Frame {}", frame.number.get());
            Tip::new(number.as_str())
                .text("Its number in the recording, counted from 1")
                .show(ui.label(number.as_str()));
            if frame.is_key {
                Tip::new("Key frame")
                    .text("It is decoded without the frames before it")
                    .show(ui.muted_label("key frame"));
            }
            let when = self.time(frame.start);
            Tip::new("Time of the frame")
                .value(when.as_str())
                .text("When it came, on the time of the ruler")
                .show(ui.label(&when));
        });
        Tip::new("Delay").text(DELAY).show(ui.muted_label(DELAY));
    }

    /// `at` as the ruler of the timeline reads it.
    fn time(&self, at: SessionTime) -> String {
        if !self.commands.dated() {
            return clock::text(at);
        }
        let zero = self.commands.captures().session().wall_zero();
        clock::date_text(at, Nanos::new(zero.0))
    }
}

/// Why a camera has no frame somewhere.
const GAP: &str = "It lost some there, or it did not record then. Go a frame back or on to reach the next one.";

/// The buttons in their order: what each does, its label, its tooltip and its key.
const BUTTONS: [(Go, &str, &str, Option<KeyboardShortcut>); 3] = [
    (
        Go::Step(FrameStep::Back),
        "Frame back",
        "Goes to the frame before, and the playhead with it",
        Some(keys::BACK),
    ),
    (
        Go::Step(FrameStep::Forward),
        "Frame forward",
        "Goes to the next frame, and the playhead with it",
        Some(keys::FORWARD),
    ),
    (
        Go::Start,
        "Start of frame",
        "Puts the playhead where the frame shown begins, and shows it on the timeline",
        None,
    ),
];
