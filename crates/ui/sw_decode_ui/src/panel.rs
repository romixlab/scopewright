//! The Decoders panel (DEC-1): the decoders the app has, and those at work on tracks.

use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use sw_panels::Api;
use ve_device::PanelCard;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

/// The menu's entry of the Decoders panel.
pub const DECODERS_INFO: WidgetInfo = WidgetInfo {
    base_title: "Decoders",
    group_path: "",
    tags: &["decoder", "protocol", "decode"],
    spawn_fn: || Box::new(DecodersWidget::default()),
};
inventory::submit!(DECODERS_INFO);

/// The Decoders panel in a tile; it reads the session again at each start.
#[derive(Default, Serialize, Deserialize)]
pub struct DecodersWidget {
    #[serde(skip)]
    panel: Option<Decoders>,
}

#[typetag::serde]
impl Widget for DecodersWidget {
    fn init(&mut self, cx: &Context) {
        self.panel = sw_panels::api(cx).map(|api| Decoders { _api: api });
    }

    fn base_title(&self) -> &'static str {
        DECODERS_INFO.base_title
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::show(self.panel.as_mut(), ui, Decoders::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The decoders the app has: attach one to tracks, set its parameters, detach it.".to_owned(),
            ..FrameSpec::default()
        }
    }
}

/// The panel over the session's commands.
struct Decoders {
    _api: Api,
}

impl Decoders {
    // TODO(DEC-1): the list from `library.decoders`, and those attached.
    fn ui(&mut self, ui: &mut Ui) {
        PanelCard::new("Decoders", "The decoders the app has and the tracks they read.").show(ui, |_ui| {});
    }
}
