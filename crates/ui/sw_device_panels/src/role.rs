//! Panels of a device under a role, each a widget kind: [role_panel!](crate::role_panel) submits one, and
//! [RoleWidget] carries whichever its tab names, saved with the layout as its kind, role and path.

use crate::PanelApi;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_panels::{Home, LaneLooks, device_source, show, tile};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// A panel of the device of a role.
pub trait RolePanel: Send + 'static {
    /// Draws it, takes what its device sent and sends what the person asked for.
    fn ui(&mut self, ui: &mut Ui);

    /// What it says of itself beside its tab, name and value: "current" and "120 mA".
    fn stats(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// Where a panel finds its device: the source its tab names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// The role of the device: `portwright0`.
    pub role: String,
    /// The path in the device's API of what the panel shows, for an element of an array: `gpio[1]`. Empty for the
    /// whole device.
    pub path: String,
}

/// A kind of [RolePanel]: what a tab of it is named and how it is made.
pub struct RolePanelKind {
    /// The kind in a layout: "portwright-meter".
    pub kind: &'static str,
    /// The tab's title: "Meter".
    pub title: &'static str,
    /// What it shows, as a sentence.
    pub about: &'static str,
    /// A new panel of the device at the place.
    pub open: fn(PanelApi, Place) -> Box<dyn RolePanel>,
}

inventory::collect!(RolePanelKind);

/// Submits a panel of a role's device as a widget a layout opens and the device view offers beside each of the traits
/// it shows.
///
/// ```ignore
/// sw_device_panels::role_panel! {
///     kind: "portwright-meter",
///     title: "Meter",
///     about: "Voltage, current and power of the plug, and the totals since the last reset.",
///     traits: [("portwright_api", "PowerMeter")],
///     view: MeterView,
/// }
/// ```
#[macro_export]
macro_rules! role_panel {
    (
        kind: $kind:expr,
        title: $title:expr,
        about: $about:expr,
        traits: [$(($krate:expr, $name:expr)),* $(,)?],
        view: $view:ty $(,)?
    ) => {
        $crate::inventory::submit!($crate::WidgetKind {
            kind: $kind,
            about: $about,
            traits: &[$($crate::TraitName { krate: $krate, name: $name }),*],
            spawn: |source| Box::new($crate::RoleWidget::new($kind, source)),
        });
        $crate::inventory::submit!($crate::RolePanelKind {
            kind: $kind,
            title: $title,
            about: $about,
            open: |api, place| Box::new($crate::ViewPanel::<$view>::new(api, place)),
        });
    };
}

/// The widget of every [RolePanel].
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RoleWidget {
    panel_kind: String,
    place: Place,
    /// How the person wants the panel's small lanes (TL-379).
    #[serde(skip_serializing_if = "LaneLooks::is_empty")]
    lanes: LaneLooks,
    #[serde(skip)]
    panel: Option<Box<dyn RolePanel>>,
    #[serde(skip)]
    home: Home,
}

impl RoleWidget {
    /// The widget of the panel `kind` on `source`; the panel is made once the app gives the widget the session.
    pub fn new(kind: &str, source: Option<&WidgetSourceOwned>) -> Self {
        let place = device_source(source).map(|source| Place { role: source.role.0.to_string(), path: source.path.to_string() });
        Self {
            panel_kind: kind.to_owned(),
            place: place.unwrap_or_default(),
            lanes: LaneLooks::default(),
            panel: None,
            home: Home::default(),
        }
    }

    /// The panel's kind; `None` for a layout of another version of the app.
    fn kind(&self) -> Option<&'static RolePanelKind> {
        inventory::iter::<RolePanelKind>.into_iter().find(|known| known.kind == self.panel_kind)
    }
}

#[typetag::serde]
impl Widget for RoleWidget {
    fn init(&mut self, cx: &Context) {
        if self.place.role.is_empty() {
            return;
        }
        self.home = Home::of(cx);
        self.panel = self
            .kind()
            .zip(PanelApi::of(cx, &self.home))
            .map(|(kind, api)| (kind.open)(api.with_looks(&self.lanes), self.place.clone()));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        self.kind().map_or("Unknown panel", |kind| kind.title)
    }

    fn widget_text(&self) -> WidgetText {
        let title = self.base_title();
        let Place { role, path } = &self.place;
        match (role.is_empty(), path.ends_with(']')) {
            (true, _) => title.into(),
            // the meter has one path, a bank is told from its neighbours by its own
            (false, false) => format!("{role} {title}").into(),
            (false, true) => format!("{role} {title} {path}").into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        tile::tell(ui, self, tile::Is::Panel);
        if self.kind().is_none() {
            let why = format!("This version of the app has no panel \"{}\".", self.panel_kind);
            ve_theme::props::notice(ui, Tone::Crit, &why);
        } else if self.place.role.is_empty() {
            ve_theme::props::notice(ui, Tone::Crit, "This panel names no device: open it from a device's API.");
        } else {
            show(self.panel.as_mut(), ui, |panel, ui| panel.ui(ui));
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: self.kind().map(|kind| kind.about.to_owned()).unwrap_or_default(),
            stats: self.panel.as_ref().map(|panel| panel.stats()).unwrap_or_default(),
            // a question at the foot of a short panel scrolls into view as it comes (DEV-34)
            scroll: egui::Vec2b::new(false, true),
            ..FrameSpec::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RoleWidget;
    use ve_widget::Widget as _;

    #[test]
    fn a_short_panel_scrolls_down_to_its_question() {
        assert!(RoleWidget::new("portwright-meter", None).frame_spec().scroll.y);
    }
}
