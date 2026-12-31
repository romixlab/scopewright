//! The view in a tile: its kind, and what a layout saves of it.

use crate::panel::CameraPanel;
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use sw_api_types::{RunId, TrackId, TrackRef, WidgetSourceOwned};
use sw_panels::{Home, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The kind of the view in a layout.
pub const CAMERA_VIEW: &str = "camera";

inventory::submit!(WidgetKind {
    kind: CAMERA_VIEW,
    about: "The frame of a recorded camera at the playhead, with its number and time, and steps from frame to frame",
    traits: &[],
    spawn: |source| {
        let bound = match source {
            Some(WidgetSourceOwned::Track(track)) => Some(Bound::from(*track)),
            _ => None,
        };
        Box::new(CameraWidget { bound, ..CameraWidget::default() })
    },
});

/// A track as a layout saves it.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Bound {
    record: [u8; 16],
    nonce: u64,
    track: u64,
}

impl Bound {
    fn track(self) -> TrackRef {
        let Self { record, nonce, track } = self;
        TrackRef { run: RunId { record, nonce }, track: TrackId(track) }
    }
}

impl From<TrackRef> for Bound {
    fn from(TrackRef { run, track }: TrackRef) -> Self {
        Self { record: run.record, nonce: run.nonce, track: track.0 }
    }
}

/// The frames of one camera.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraWidget {
    /// Settings: the camera's track, by the name a report of the window reads it.
    bound: Option<Bound>,
    #[serde(skip)]
    panel: Option<CameraPanel>,
    #[serde(skip)]
    home: Home,
}

#[typetag::serde]
impl Widget for CameraWidget {
    fn init(&mut self, cx: &Context) {
        self.home = Home::of(cx);
        let through = sw_panels::api(cx, &self.home).zip(sw_panels::commands(cx));
        self.panel = through.zip(self.bound).map(|(through, bound)| CameraPanel::new(through, bound.track()));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
        if let Some(panel) = &mut self.panel {
            panel.moved();
        }
    }

    fn base_title(&self) -> &'static str {
        "Camera"
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.bound.is_none() {
            ve_theme::props::notice(ui, Tone::Crit, "This view names no camera: open it from the menu of a camera's lane.");
            return;
        }
        sw_panels::show(self.panel.as_mut(), ui, CameraPanel::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        let frame = self.panel.as_ref().and_then(CameraPanel::number);
        FrameSpec {
            about: "The frame of a recorded camera at the playhead. The buttons and the keys , and . go one frame back and on, and \
                    the playhead of the timeline goes with them. Where the camera has a gap, no frame shows."
                .to_owned(),
            stats: frame.into_iter().map(|number| ("frame".to_owned(), number.to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
