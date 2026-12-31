//! The panel in a tile: its kind, and what a layout saves of it.

use crate::panel::TrafficPanel;
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use sw_panels::{Home, WidgetKind};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The kind of the panel in a layout.
pub const TRAFFIC: &str = "traffic";

inventory::submit!(WidgetKind {
    kind: TRAFFIC,
    about: "The network cards and USB buses of this PC: what a capture of their packets sees, and its start and stop",
    traits: &[],
    spawn: |_| Box::new(TrafficWidget::default()),
});

/// What the person chose.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Chosen {
    /// The ticked sources by their ids.
    pub(crate) sources: BTreeSet<String>,
    /// The packets for other PCs too.
    pub(crate) others: bool,
    /// The settings of the module that are not its own, a JSON object by group and field.
    pub(crate) settings: String,
}

/// The live traffic of this PC.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrafficWidget {
    /// Settings.
    chosen: Chosen,
    #[serde(skip)]
    panel: Option<TrafficPanel>,
    #[serde(skip)]
    home: Home,
}

#[typetag::serde]
impl Widget for TrafficWidget {
    fn init(&mut self, cx: &Context) {
        self.home = Home::of(cx);
        let through = sw_panels::api(cx, &self.home).zip(sw_panels::commands(cx));
        self.panel = through.map(TrafficPanel::new);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        "Live traffic"
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let chosen = &mut self.chosen;
        sw_panels::show(self.panel.as_mut(), ui, |panel, ui| panel.ui(ui, chosen));
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The packets that this PC sends and receives over its network cards and USB buses, recorded onto the tape as \
                    they come. Nothing is captured until you press Record here."
                .to_owned(),
            ..FrameSpec::default()
        }
    }
}
