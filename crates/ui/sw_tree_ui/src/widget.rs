//! The generic device view as a widget of the app's tiles: a layout opens it on a device's role with
//! `layouts.open_widget("device-api", role)`, and it keeps the role and its settings with its tab.

use crate::panel::TreePanel;
use crate::state::Settings;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_fields_ui::DeviceFields;
use sw_panels::{DEVICE_API, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The tab's title when it names no role.
const TITLE: &str = "Device API";

inventory::submit!(WidgetKind {
    kind: DEVICE_API,
    about: "A device's whole API: call any method, read and write any property, watch any stream",
    traits: &[],
    spawn: |source| Box::new(DeviceApiWidget::new(
        sw_panels::device_source(source).map(|source| source.role.0.as_str().to_owned()).unwrap_or_default()
    )),
});

/// The generic view of the device of one role.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceApiWidget {
    role: String,
    settings: Settings,
    #[serde(skip)]
    panel: Option<TreePanel>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl DeviceApiWidget {
    /// The view of the device of `role`; it reaches the device once the app gives it the session.
    pub fn new(role: String) -> Self {
        Self { role, ..Self::default() }
    }
}

#[typetag::serde]
impl Widget for DeviceApiWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        let role = self.role.clone();
        self.panel = match sw_panels::asking(cx, &self.home) {
            Some(Ok(asking)) => Some(TreePanel::asking(asking, role)),
            Some(Err(why)) => sw_panels::api(cx, &self.home).map(|api| TreePanel::new(api, role).cannot_ask(why.to_string())),
            None => None,
        };
        if let (Some(commands), Some(api)) = (sw_panels::commands(cx), sw_panels::api(cx, &self.home)) {
            self.panel = self.panel.take().map(|panel| panel.dragging(DeviceFields::new(commands, api)));
        }
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        if self.role.is_empty() {
            TITLE.into()
        } else {
            format!("{} API", self.role).into()
        }
    }

    fn ui(&mut self, ui: &mut Ui, cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.role.is_empty() {
            ve_theme::props::notice(ui, Tone::Crit, "This view names no device: open it from a device's card.");
            return;
        }
        let Self { settings, panel, .. } = self;
        sw_panels::show(panel.as_mut(), ui, |panel, ui| panel.ui(ui, settings));
        sw_terminal_ask::tell_terminal(ui.ctx(), || sw_panels::commands(cx).map(|commands| commands.focused()));
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The device's API from its introspection: call any method, read and write any property, watch any \
                    stream, and open a dedicated view where one exists."
                .to_owned(),
            stats: self.panel.iter().map(|panel| ("streams watched".to_owned(), panel.watched().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
