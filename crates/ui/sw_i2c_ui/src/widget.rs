//! The tile as a widget of the app: the dedicated view of `ww_i2c::I2c`, which the device view opens on a bus with
//! `layouts.open_widget("i2c-commander", {role, "i2c[0]"})`; it keeps the role and the bus with its tab.

use crate::tile::BusTile;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_device_panels::PanelApi;
use sw_i2c::BadBus;
use sw_panels::{TraitName, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The widget's kind in a layout. It is the name of the view this one took the place of: saved layouts hold it.
pub const I2C_COMMANDER: &str = "i2c-commander";

/// The tab's title when it names no bus.
const TITLE: &str = "I2C";

inventory::submit!(WidgetKind {
    kind: I2C_COMMANDER,
    about: "An I2C bus: its power, chips, registers by name, and transactions, saved per bus",
    traits: &[TraitName { krate: sw_i2c::I2C_CRATE, name: sw_i2c::I2C_TRAIT }],
    spawn: |source| {
        let (role, bus) = sw_panels::device_source(source)
            .map(|source| (source.role.0.as_str(), source.path.as_str()))
            .unwrap_or_default();
        Box::new(I2cWidget::new(role.to_owned(), bus.to_owned()))
    },
});

/// The tile of one bus of the device of one role.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct I2cWidget {
    role: String,
    bus: String,
    /// The tile once the app gave the session, or why the role and the bus name none.
    #[serde(skip)]
    tile: Option<Result<BusTile, BadBus>>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl I2cWidget {
    /// The tile of the bus at the path `bus` of the device of `role`; it reaches the bus once the app gives it
    /// the session.
    pub fn new(role: String, bus: String) -> Self {
        Self { role, bus, ..Self::default() }
    }
}

#[typetag::serde]
impl Widget for I2cWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.tile = sw_panels::api(cx, &self.home)
            .zip(PanelApi::of(cx, &self.home).zip(PanelApi::asking_all(cx, &self.home)))
            .map(|(api, asking)| BusTile::new(api, asking, &self.role, &self.bus));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        if self.bus.is_empty() {
            TITLE.into()
        } else {
            format!("{} {}", self.role, self.bus).into()
        }
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.role.is_empty() || self.bus.is_empty() {
            ve_theme::props::notice(ui, Tone::Crit, "This view names no I2C bus: open it from a device's API.");
            return;
        }
        match &mut self.tile {
            Some(Err(why)) => drop(ve_theme::props::notice(ui, Tone::Crit, format!("{} {}: {why}", self.role, self.bus))),
            tile => sw_panels::show(tile.as_mut().and_then(|tile| tile.as_mut().ok()), ui, BusTile::ui),
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        let saved = self.tile.iter().flatten().filter_map(|tile| tile.bus().file());
        FrameSpec {
            about: "One I2C bus: turns it on at a level and a speed, scans it, shows each chip's registers by name or as a \
                    grid, reads them on a timer as a chart, and sends and saves single transactions."
                .to_owned(),
            stats: saved.map(|file| ("transactions".to_owned(), file.transactions.len().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
