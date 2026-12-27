//! The farm as a widget of the app's tiles.

use super::{Farm, Look};
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use sw_panels::{LaneHost, LaneLooks};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

/// The menu's entry of the farm.
pub const FARM_INFO: WidgetInfo = WidgetInfo {
    base_title: "Farm",
    group_path: "",
    tags: &["farm", "dongles", "portwright", "power", "cycle", "update", "rack"],
    spawn_fn: || Box::new(FarmWidget::default()),
};
inventory::submit!(FARM_INFO);

/// The farm in a tile. How it and its lanes show is saved; what is picked is not.
#[derive(Default, Serialize, Deserialize)]
pub struct FarmWidget {
    #[serde(default)]
    look: Look,
    /// How the person wants the lane of each dongle, by its role (TL-379).
    #[serde(default, skip_serializing_if = "LaneLooks::is_empty")]
    lanes: LaneLooks,
    #[serde(skip)]
    farm: Option<Farm>,
    #[serde(skip)]
    home: sw_panels::Home,
}

#[typetag::serde]
impl Widget for FarmWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        let given = sw_panels::api(cx, &self.home).zip(sw_panels::commands(cx));
        self.farm = given.map(|(api, commands)| {
            let lanes = LaneHost::new(commands, self.home.clone(), self.lanes.clone());
            Farm::new(api, self.look, lanes)
        });
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        FARM_INFO.base_title
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        sw_panels::show(self.farm.as_mut(), ui, Farm::ui);
        if let Some(farm) = &self.farm {
            self.look = farm.look();
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        let counts = self.farm.as_ref().map(Farm::counts);
        let stats = counts.into_iter().flat_map(|(all, near)| {
            [
                ("dongles".to_owned(), all.to_string()),
                ("followed closely".to_owned(), near.to_string()),
            ]
        });
        FrameSpec {
            about: "Every dongle the session lists as a tile, by the computer it sits on: its current, its console, its \
                    switch and its power cycle. The buttons act on all of them or on the picked ones."
                .to_owned(),
            stats: stats.collect(),
            scroll: egui::Vec2b::new(false, true),
            ..FrameSpec::default()
        }
    }
}
