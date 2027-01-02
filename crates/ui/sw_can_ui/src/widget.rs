//! The panel as a widget of the app: the dedicated view of `ww_can_bus::Can`, which the device view opens on a bus with
//! `layouts.open_widget("can-bus", {role, "can[0]"})`; it keeps the role, the bus, how it shows the
//! frames and which sections are open with its tab. The menu of a lane of CAN frames opens it on the track instead, without a
//! device (CAN-6).

use crate::frames::Shown;
use crate::panel::CanPanel;
use crate::sections::Sections;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{WidgetRefOwned, WidgetSourceOwned};
use sw_can::{CAN_CRATE, CAN_TRAIT};
use sw_commands::Commands;
use sw_linked_ui::{Bound, Follow, missing_ui};
use sw_panels::{TraitName, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Owner, Widget};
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
        if let Some(track) = Bound::of(source) {
            return Box::new(CanWidget::of_track(track));
        }
        let (role, bus) = sw_panels::device_source(source)
            .map(|source| (source.role.0.as_str(), source.path.as_str()))
            .unwrap_or_default();
        Box::new(CanWidget::new(role.to_owned(), bus.to_owned()))
    },
});

/// The panel of one bus of the device of one role, or of a recorded track.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CanWidget {
    role: String,
    bus: String,
    /// The recorded track it shows in place of a bus; a layout saved before there was one names a bus.
    #[serde(skip_serializing_if = "Option::is_none")]
    track: Option<Bound>,
    shown: Shown,
    sections: Sections,
    #[serde(skip)]
    panel: Option<CanPanel>,
    /// The window it is in, also for the work of a hidden tab.
    #[serde(skip)]
    home: sw_panels::Home,
    /// The project of the track.
    #[serde(skip)]
    follow: Follow,
    #[serde(skip)]
    commands: Option<Commands>,
    #[serde(skip)]
    api: Option<sw_panels::Api>,
}

impl CanWidget {
    /// The panel of the bus at the path `bus` of the device of `role`; it reaches the bus once the app gives it the session.
    pub fn new(role: String, bus: String) -> Self {
        Self { role, bus, ..Self::default() }
    }

    /// The panel of the recorded `track`, its signals open: they are what its lane's menu names.
    pub fn of_track(track: Bound) -> Self {
        let sections = Sections { signals: true, ..Sections::default() };
        Self { track: Some(track), sections, ..Self::default() }
    }

    fn is_blank(&self) -> bool {
        self.track.is_none() && (self.role.is_empty() || self.bus.is_empty())
    }

    /// Shows the recorded track when the source it was opened on is the bus of a log, which no device has.
    fn become_track(&mut self) {
        let found = self.panel.as_ref().and_then(CanPanel::log_track);
        if let Some(track) = found {
            (self.track, self.panel) = (Some(Bound::from(track)), None);
            self.sections.signals = true;
        }
    }

    /// Follows the project of the track and makes the panel anew when the track lies in another store.
    fn follow_track(&mut self, track: Bound) {
        self.follow.look(self.commands.as_ref(), Some(track.track().run), &mut self.panel);
        if self.panel.is_some() || self.follow.missing().is_some() {
            return;
        }
        if let (Some(api), Some(commands)) = (&self.api, &self.commands) {
            let captures = self.follow.captures(commands);
            let panel = CanPanel::of_track(api.clone(), (commands.clone(), captures), track.track(), self.shown);
            self.panel = Some(panel.with_sections(self.sections));
        }
    }

    /// The panel as the layout names it.
    fn named(&self) -> Option<WidgetRefOwned> {
        let source = match self.track {
            Some(track) => WidgetSourceOwned::Track(track.track()),
            None => WidgetSourceOwned::Device(sw_panels::bus_source(&self.role, &self.bus).ok()?),
        };
        let kind = MaxLen::new(CAN_BUS.to_owned()).ok()?;
        Some(WidgetRefOwned { kind, source: Some(source), instance: 0 })
    }
}

#[typetag::serde]
impl Widget for CanWidget {
    fn init(&mut self, cx: &Context) {
        let (role, bus, shown, sections) = (self.role.clone(), self.bus.clone(), self.shown, self.sections);
        self.home = sw_panels::Home::of(cx);
        self.api = sw_panels::api(cx, &self.home);
        self.commands = sw_panels::commands(cx);
        self.follow.init(cx, &self.home);
        if self.track.is_some() {
            // the panel comes once the project of the track is found
            return;
        }
        let logs = self.commands.clone();
        self.panel = self
            .api
            .clone()
            .map(|api| CanPanel::new(api, role, bus, shown).with_sections(sections).with_logs(logs));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        if let Some(title) = self.panel.as_ref().and_then(CanPanel::track_title) {
            return title.into();
        }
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
        self.become_track();
        if let Some(track) = self.track {
            self.follow_track(track);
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
            ve_theme::props::notice(
                ui,
                Tone::Crit,
                "This view names no CAN bus: open it from a device's API, or from the menu of a lane of CAN frames.",
            );
            return;
        }
        if let (Some(track), Some(commands)) = (self.track, self.commands.clone()) {
            let captures = self.follow.captures(&commands);
            self.follow.look_for(ui.ctx(), &captures, &[track.track()]);
            if let Some(missing) = self.follow.missing() {
                missing_ui(ui, self, missing, (CAN_BUS, Some(WidgetSourceOwned::Track(track.track()))));
                return;
            }
        }
        sw_panels::show(self.panel.as_mut(), ui, CanPanel::ui);
        if let Some(panel) = &self.panel {
            (self.shown, self.sections) = (panel.shown(), panel.sections());
        }
    }

    /// The project of the track; the bus of a device is of none.
    fn owner(&self) -> Option<Owner> {
        self.track?;
        self.follow.owner(self.commands.as_ref()?)
    }

    fn frame_spec(&self) -> FrameSpec {
        let identifiers = self.panel.as_ref().map(|panel| panel.table().rows().count());
        FrameSpec {
            about: "One CAN bus, or a recorded track of one: the frames it receives, as they come or a row per identifier with the count, the period and \
                    the last data, the signals of a DBC file, the bus's state, and frames to send once or on a timer. Closing it stops \
                    the timers it started."
                .to_owned(),
            stats: identifiers.into_iter().map(|count| ("identifiers".to_owned(), count.to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{RunId, TrackId, TrackRef};

    #[test]
    fn a_layout_keeps_the_track_and_one_saved_before_still_names_its_bus() {
        let track = TrackRef { run: RunId { record: [0xa7; 16], nonce: 3 }, track: TrackId(5) };
        let source = WidgetSourceOwned::Track(track);
        let widget = CanWidget::of_track(Bound::of(Some(&source)).expect("a track"));
        let text = serde_json::to_string(&widget).expect("it writes");
        let kept: CanWidget = serde_json::from_str(&text).expect("it reads");
        assert_eq!(kept.track.map(|track| track.track()), Some(track));
        assert!(kept.sections.signals && !kept.is_blank());

        let old: CanWidget = serde_json::from_str(r#"{"role":"pw0","bus":"can[0]"}"#).expect("it reads");
        assert_eq!((old.role.as_str(), old.bus.as_str(), old.track.is_none()), ("pw0", "can[0]", true));
        assert!(!serde_json::to_string(&old).expect("it writes").contains("track"), "a bus is saved as before");
    }
}
