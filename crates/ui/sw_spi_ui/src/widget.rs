//! The panel as a widget of the app: the dedicated view of `ww_spi::Spi`, which the device view opens on a bus with
//! `layouts.open_widget("spi-bus", {role, "spi[0]"})`; it keeps the role and the bus with its tab.

use crate::panel::SpiPanel;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_panels::{TraitName, WidgetKind};
use sw_spi::{SPI_CRATE, SPI_TRAIT};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The widget's kind in a layout.
pub const SPI_BUS: &str = "spi-bus";

/// The tab's title when it names no bus.
const TITLE: &str = "SPI";

inventory::submit!(WidgetKind {
    kind: SPI_BUS,
    about: "An SPI bus: its transfers as they come, bytes to send with the answer beside them, and a watch of the bus",
    traits: &[TraitName { krate: SPI_CRATE, name: SPI_TRAIT }],
    spawn: |source| {
        let (role, bus) = sw_panels::device_source(source)
            .map(|source| (source.role.0.as_str(), source.path.as_str()))
            .unwrap_or_default();
        Box::new(SpiWidget::new(role.to_owned(), bus.to_owned()))
    },
});

/// The panel of one bus of the device of one role.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpiWidget {
    role: String,
    bus: String,
    #[serde(skip)]
    panel: Option<SpiPanel>,
    /// The window it is in, also for the work of a hidden tab.
    #[serde(skip)]
    home: sw_panels::Home,
}

impl SpiWidget {
    /// The panel of the bus at the path `bus` of the device of `role`; it reaches the bus once the app gives it the session.
    pub fn new(role: String, bus: String) -> Self {
        Self { role, bus, ..Self::default() }
    }

    fn is_blank(&self) -> bool {
        self.role.is_empty() || self.bus.is_empty()
    }
}

#[typetag::serde]
impl Widget for SpiWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        let session = sw_panels::api(cx, &self.home).zip(sw_panels::commands(cx));
        self.panel = session.map(|(api, commands)| SpiPanel::new(api, commands, self.role.clone(), self.bus.clone()));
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

    /// Also runs while the tab is hidden: an answer on its way is taken.
    fn logic(&mut self, _cx: &Context) {
        if self.is_blank() {
            return;
        }
        if let (Some(panel), Some(ctx)) = (&mut self.panel, self.home.ctx()) {
            panel.logic(&ctx);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.is_blank() {
            ve_theme::props::notice(ui, Tone::Crit, "This view names no SPI bus: open it from a device's API.");
            return;
        }
        sw_panels::show(self.panel.as_mut(), ui, SpiPanel::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        let listed = self.panel.as_ref().map(SpiPanel::listed);
        FrameSpec {
            about: "One SPI bus: the newest transfers sent and watched, what went out beside what came in, bytes to send in hex, a watch \
                    of the bus, and how the bus is set up. Only its button \"Set up the bus\" changes the configuration."
                .to_owned(),
            stats: listed.into_iter().map(|count| ("transfers".to_owned(), count.to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
