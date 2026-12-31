//! The panel as a widget of the app: the dedicated view of `ww_can_bus::Can`, which the device view opens on a bus with
//! `layouts.open_widget("can-bus", {role, "can[0]"})`; it keeps the role, the bus, how it shows the
//! frames and which sections are open with its tab.

use crate::frames::Shown;
use crate::panel::CanPanel;
use crate::request;
use crate::sections::Sections;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{WidgetRefOwned, WidgetSourceOwned};
use sw_can::{CAN_CRATE, CAN_TRAIT};
use sw_panels::{TraitName, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};
use ww_api::prelude::MaxLen;

/// The widget's kind in a layout.
pub const CAN_BUS: &str = "can-bus";

/// The tab's title when it names no bus.
const TITLE: &str = "CAN";

inventory::submit!(WidgetKind {
    kind: CAN_BUS,
    about: "A CAN bus: its frames as they come or a row per identifier, its signals, and frames to send once or on a timer",
    traits: &[TraitName { krate: CAN_CRATE, name: CAN_TRAIT }],
    spawn: |source| {
        let (role, bus) = sw_panels::device_source(source)
            .map(|source| (source.role.0.as_str(), source.path.as_str()))
            .unwrap_or_default();
        Box::new(CanWidget::new(role.to_owned(), bus.to_owned()))
    },
});

/// The panel of one bus of the device of one role.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CanWidget {
    role: String,
    bus: String,
    shown: Shown,
    sections: Sections,
    #[serde(skip)]
    panel: Option<CanPanel>,
    /// The window it is in, also for the work of a hidden tab.
    #[serde(skip)]
    home: sw_panels::Home,
}

impl CanWidget {
    /// The panel of the bus at the path `bus` of the device of `role`; it reaches the bus once the app gives it the session.
    pub fn new(role: String, bus: String) -> Self {
        Self { role, bus, ..Self::default() }
    }

    fn is_blank(&self) -> bool {
        self.role.is_empty() || self.bus.is_empty()
    }

    /// The panel as the layout names it.
    fn named(&self) -> Option<WidgetRefOwned> {
        let source = request::source(&self.role, &self.bus).ok()?;
        let kind = MaxLen::new(CAN_BUS.to_owned()).ok()?;
        Some(WidgetRefOwned {
            kind,
            source: Some(WidgetSourceOwned::Device(source)),
            instance: 0,
        })
    }
}

#[typetag::serde]
impl Widget for CanWidget {
    fn init(&mut self, cx: &Context) {
        let (role, bus, shown, sections) = (self.role.clone(), self.bus.clone(), self.shown, self.sections);
        self.home = sw_panels::Home::of(cx);
        self.panel = sw_panels::api(cx, &self.home).map(|api| CanPanel::new(api, role, bus, shown).with_sections(sections));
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

    /// Also runs while the tab is hidden: the bus goes on sending, and the counts of its identifiers go on.
    fn logic(&mut self, _cx: &Context) {
        if self.is_blank() {
            return;
        }
        if let (Some(panel), Some(ctx)) = (&mut self.panel, self.home.ctx()) {
            panel.logic(&ctx);
            if panel.may_close()
                && let Some(named) = self.named()
            {
                sw_panels::ask_to_close(&ctx, &*self, named);
            }
        }
    }

    /// While the panel sends frames on a timer, it says that they stop with it, and asks.
    fn close_asked(&mut self, _ctx: &egui::Context) -> bool {
        self.panel.as_mut().is_some_and(CanPanel::close_asked)
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.is_blank() {
            ve_theme::props::notice(ui, Tone::Crit, "This view names no CAN bus: open it from a device's API.");
            return;
        }
        sw_panels::show(self.panel.as_mut(), ui, CanPanel::ui);
        if let Some(panel) = &self.panel {
            (self.shown, self.sections) = (panel.shown(), panel.sections());
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        let identifiers = self.panel.as_ref().map(|panel| panel.table().rows().count());
        FrameSpec {
            about: "One CAN bus: the frames it receives, as they come or a row per identifier with the count, the period and \
                    the last data, the signals of a DBC file, the bus's state, and frames to send once or on a timer. Closing it stops \
                    the timers it started."
                .to_owned(),
            stats: identifiers.into_iter().map(|count| ("identifiers".to_owned(), count.to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
