//! The commander as a widget of the app's tiles: the dedicated view of `ww_i2c::I2c`, which the device view opens on
//! a bus with `layouts.open_widget("i2c-commander", {role, "i2c[0]"})`; it keeps the role and the bus with its tab.

use crate::panel::CommanderPanel;
use crate::tile::BusTile;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_panels::{PanelApi, TraitName, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The widget's kind in a layout.
pub const I2C_COMMANDER: &str = "i2c-commander";

/// The tab's title when it names no bus.
const TITLE: &str = "I2C";

inventory::submit!(WidgetKind {
    kind: I2C_COMMANDER,
    about: "An I2C bus: read, write and write-read transactions, saved per bus",
    traits: &[TraitName { krate: sw_i2c::I2C_CRATE, name: sw_i2c::I2C_TRAIT }],
    spawn: |source| {
        let (role, bus) = sw_panels::device_source(source)
            .map(|source| (source.role.0.as_str(), source.path.as_str()))
            .unwrap_or_default();
        Box::new(I2cWidget::new(role.to_owned(), bus.to_owned()))
    },
});

/// The commander of one bus of the device of one role.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct I2cWidget {
    role: String,
    bus: String,
    #[serde(skip)]
    panel: Option<CommanderPanel>,
    /// The tile that takes the panel's place piece by piece (I2C-4).
    #[serde(skip)]
    tile: Option<BusTile>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl I2cWidget {
    /// The commander of the bus at the path `bus` of the device of `role`; it reaches the bus once the app gives it
    /// the session.
    pub fn new(role: String, bus: String) -> Self {
        Self { role, bus, ..Self::default() }
    }
}

#[typetag::serde]
impl Widget for I2cWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        let (role, bus) = (self.role.clone(), self.bus.clone());
        // a role or a path that names no bus has no tile; the panel says why
        self.tile = sw_panels::api(cx, &self.home)
            .zip(PanelApi::of(cx, &self.home))
            .and_then(|(api, pins)| BusTile::new(api, pins, &role, &bus).ok());
        self.panel = sw_panels::api(cx, &self.home).map(|api| CommanderPanel::new(api, role, bus));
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
        if let Some(tile) = &mut self.tile {
            tile.ui(ui);
        }
        sw_panels::show(self.panel.as_mut(), ui, CommanderPanel::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "Read, write and write-read transactions on one I2C bus, sent one at a time and saved as the \
                    bus's list for the next session; and a chip's registers by name, read and written."
                .to_owned(),
            stats: self.panel.iter().map(|panel| ("transactions".to_owned(), panel.rows().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
