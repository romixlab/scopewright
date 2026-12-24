//! The farm as a widget of the app's tiles.

use super::{Farm, Look};
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use sw_dfu::FirmwareUpdater;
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

/// The farm in a tile. How it shows is saved; what is picked is not.
#[derive(Serialize, Deserialize)]
pub struct FarmWidget {
    #[serde(default)]
    look: Look,
    #[serde(skip)]
    farm: Option<Farm>,
    /// What writes the firmware, where the app has something that does.
    #[serde(skip, default = "sw_dfu::linked")]
    updater: Option<&'static dyn FirmwareUpdater>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl Default for FarmWidget {
    fn default() -> Self {
        Self::with_updater(sw_dfu::linked())
    }
}

impl FarmWidget {
    /// A farm whose firmware `updater` writes, in place of the one the app links.
    pub fn with_updater(updater: Option<&'static dyn FirmwareUpdater>) -> Self {
        Self {
            look: Look::default(),
            farm: None,
            updater,
            home: sw_panels::Home::default(),
        }
    }
}

#[typetag::serde]
impl Widget for FarmWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.farm = sw_panels::api(cx, &self.home).map(|api| Farm::new(api, self.look, self.updater));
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
