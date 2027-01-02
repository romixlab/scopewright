//! The Devices panel as a widget of the app's tiles: it takes the session's commands from the widgets' context.

use crate::sound::tell_record;
use crate::{DEVICES_TITLE, DevicesPanel};
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

/// The menu's entry of the Devices panel.
pub const DEVICES_INFO: WidgetInfo = WidgetInfo {
    base_title: DEVICES_TITLE,
    group_path: "",
    tags: &["devices", "hub", "connect", "identify", "roles"],
    spawn_fn: || Box::new(DevicesWidget::default()),
};
inventory::submit!(DEVICES_INFO);

/// Whether `widget` is the Devices panel.
pub fn is_devices(widget: &dyn Widget) -> bool {
    widget.base_title() == DEVICES_INFO.base_title
}

/// The Devices panel in a tile; nothing of it is saved, since it reads the hub again at each start.
#[derive(Default, Serialize, Deserialize)]
pub struct DevicesWidget {
    #[serde(skip)]
    panel: Option<DevicesPanel>,
    #[serde(skip)]
    home: sw_panels::Home,
}

#[typetag::serde]
impl Widget for DevicesWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.panel = sw_device_panels::PanelApi::asking_all(cx, &self.home).map(DevicesPanel::new);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        DEVICES_INFO.base_title
    }

    fn ui(&mut self, ui: &mut Ui, cx: &Context, _id: Id) {
        if let Some(panel) = &mut self.panel {
            panel.offer(sw_panels::commands(cx).map(|commands| commands.module_entries()).unwrap_or_default());
            panel.protect(&|| sw_device_panels::PanelApi::of(cx, &self.home));
        }
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), DevicesPanel::ui);
        sw_module_menus::tell_call(ui.ctx(), || sw_panels::commands(cx).map(|commands| commands.focused()));
        tell_record(ui.ctx(), || sw_panels::commands(cx).map(|commands| commands.focused()));
        sw_terminal_ask::tell_terminal(ui.ctx(), || sw_panels::commands(cx).map(|commands| commands.focused()));
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The devices the WireWeaver hub finds: role, label, serial number, firmware, state and route; \
                    find one by its LEDs, connect and disconnect it."
                .to_owned(),
            stats: self.panel.iter().map(|p| ("devices".to_owned(), p.devices().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
