//! The Agents panel as a widget of the app's tiles: it takes the session's commands from the widgets' context.

use crate::{AGENTS_TITLE, AgentsPanel, Api};
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

/// The menu's entry of the Agents panel.
pub const AGENTS_INFO: WidgetInfo = WidgetInfo {
    base_title: AGENTS_TITLE,
    group_path: "",
    tags: &["agents", "approvals", "grants", "policy"],
    spawn_fn: || Box::new(AgentsWidget::default()),
};
inventory::submit!(AGENTS_INFO);

/// Whether `widget` is the Agents panel.
pub fn is_agents(widget: &dyn Widget) -> bool {
    widget.base_title() == AGENTS_INFO.base_title
}

/// The Agents panel in a tile; nothing of it is saved, since it reads the session again at each start.
#[derive(Default, Serialize, Deserialize)]
pub struct AgentsWidget {
    #[serde(skip)]
    panel: Option<AgentsPanel>,
}

#[typetag::serde]
impl Widget for AgentsWidget {
    fn init(&mut self, cx: &Context) {
        self.panel = sw_panels::commands(cx).map(|commands| {
            let api: Api = Arc::new(commands.clone().served());
            AgentsPanel::new(api, Arc::new(move || commands.now()))
        });
    }

    fn base_title(&self) -> &'static str {
        AGENTS_INFO.base_title
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        match &mut self.panel {
            Some(panel) => panel.ui(ui),
            None => {
                ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this panel no command API.");
            }
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The agents and tools connected to the session, the calls they wait on, the grants, the policy and \
                    the stop."
                .to_owned(),
            stats: self.panel.iter().map(|p| ("waiting calls".to_owned(), p.waiting().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
