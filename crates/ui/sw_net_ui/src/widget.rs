//! The panel in a tile: its kind, and what a layout saves of it.

use crate::model::Asked;
use crate::panel::PacketsPanel;
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{RunId, TrackId, TrackRef, WidgetSourceOwned};
use sw_panels::{Home, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The kind of the panel in a layout.
pub const PACKETS_VIEW: &str = "packets";

inventory::submit!(WidgetKind {
    kind: PACKETS_VIEW,
    about: "The packets of a network capture by a filter, one of them as a tree of its fields and as bytes",
    traits: &[],
    spawn: |source| {
        let bound = match source {
            Some(WidgetSourceOwned::Track(track)) => Some(Bound::from(*track)),
            _ => None,
        };
        Box::new(PacketsWidget { bound, ..PacketsWidget::default() })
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

/// The packets of one frames track.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PacketsWidget {
    /// Settings: the track, by the name a report of the window reads it.
    bound: Option<Bound>,
    /// Settings: the filter in force.
    filter: String,
    #[serde(skip)]
    panel: Option<PacketsPanel>,
    #[serde(skip)]
    home: Home,
}

#[typetag::serde]
impl Widget for PacketsWidget {
    fn init(&mut self, cx: &Context) {
        self.home = Home::of(cx);
        let api = sw_panels::api(cx, &self.home);
        let asked = self.bound.map(|bound| Asked::of(bound.track(), self.filter.clone()));
        self.panel = api.zip(asked).map(|(api, asked)| PacketsPanel::new(api, asked));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        "Packets"
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.bound.is_none() {
            ve_theme::props::notice(ui, Tone::Crit, "This view names no capture: open it on the packets track of one.");
            return;
        }
        sw_panels::show(self.panel.as_mut(), ui, PacketsPanel::ui);
        if let Some(panel) = &self.panel {
            panel.filter().clone_into(&mut self.filter);
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The packets of a network capture. A filter names fields, as udp.port == 53. A click on a packet shows \
                    its layers and its bytes."
                .to_owned(),
            stats: self.panel.iter().map(|panel| ("packets shown".to_owned(), panel.shown().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
