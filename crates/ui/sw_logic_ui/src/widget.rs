//! The panel as a widget of the app: the dedicated view of `ww_logic_analyzer::LogicAnalyzer`, which the device view opens on
//! an analyzer with `layouts.open_widget("logic-analyzer", {role, "logic"})`. It keeps the role, the analyzer and the settings
//! of the next capture with its tab.

use crate::draft::Draft;
use crate::panel::LogicPanel;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_logic::port::{ANALYZER_TRAIT, LOGIC_CRATE};
use sw_panels::{TraitName, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The widget's kind in a layout.
pub const LOGIC_ANALYZER: &str = "logic-analyzer";

/// The tab's title when it names no analyzer.
const TITLE: &str = "Logic analyzer";

inventory::submit!(WidgetKind {
    kind: LOGIC_ANALYZER,
    about: "A logic analyzer: its channels, rate, depth and trigger, and a capture of them onto a lane",
    traits: &[TraitName { krate: LOGIC_CRATE, name: ANALYZER_TRAIT }],
    spawn: |source| {
        let (role, analyzer) = sw_panels::device_source(source)
            .map(|source| (source.role.0.as_str(), source.path.as_str()))
            .unwrap_or_default();
        Box::new(LogicWidget::new(role.to_owned(), analyzer.to_owned()))
    },
});

/// The panel of one logic analyzer of the device of one role.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LogicWidget {
    role: String,
    analyzer: String,
    draft: Draft,
    #[serde(skip)]
    panel: Option<LogicPanel>,
    /// The window it is in, also for the work of a hidden tab.
    #[serde(skip)]
    home: sw_panels::Home,
}

impl LogicWidget {
    /// The panel of the analyzer at the path `analyzer` of the device of `role`; it reaches it once the app gives it the
    /// session.
    pub fn new(role: String, analyzer: String) -> Self {
        Self { role, analyzer, ..Self::default() }
    }

    fn is_blank(&self) -> bool {
        self.role.is_empty() || self.analyzer.is_empty()
    }
}

#[typetag::serde]
impl Widget for LogicWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        let api = sw_panels::api(cx, &self.home);
        self.panel = api.map(|api| LogicPanel::new(api, &self.role, &self.analyzer, self.draft.clone()));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        if self.is_blank() {
            TITLE.into()
        } else {
            format!("{} {}", self.role, self.analyzer).into()
        }
    }

    /// Also runs while the tab is hidden: a capture goes on, and its end is told.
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
            let text = "This view names no logic analyzer: open it from a device's API.";
            ve_theme::props::notice(ui, Tone::Crit, text);
            return;
        }
        sw_panels::show(self.panel.as_mut(), ui, LogicPanel::ui);
        if let Some(panel) = &self.panel
            && panel.draft() != &self.draft
        {
            self.draft = panel.draft().clone();
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "One logic analyzer of a device: the channels to capture, the rate, the depth and what the capture waits for. A \
                    capture goes onto a lane of the timeline, and an undo takes it back. It goes on when this view is closed."
                .to_owned(),
            ..FrameSpec::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_keeps_the_analyzer_and_its_settings() {
        let mut widget = LogicWidget::new("la0".to_owned(), "logic".to_owned());
        widget.draft.tick(ww_si::Index::new(2), true);
        let text = serde_json::to_string(&widget).expect("it writes");
        let kept: LogicWidget = serde_json::from_str(&text).expect("it reads");
        assert_eq!((kept.role.as_str(), kept.analyzer.as_str()), ("la0", "logic"));
        assert_eq!(kept.draft, widget.draft, "{text}");
        assert!(!kept.is_blank(), "it names an analyzer");
        let bare: LogicWidget = serde_json::from_str("{}").expect("it reads");
        assert!(bare.is_blank(), "it names none");
    }
}
