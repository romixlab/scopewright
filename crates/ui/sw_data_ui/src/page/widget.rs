//! The page as a widget of the app's tiles.

use super::DataPanel;
use crate::finder::Look;
use crate::wish::{self, SessionInFront};
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

/// The list's title, also its tab's name.
pub const DATA_TITLE: &str = "Data";

/// The menu's entry of the page.
pub const DATA_INFO: WidgetInfo = WidgetInfo {
    base_title: DATA_TITLE,
    group_path: "",
    tags: &["data", "files", "tables", "scripts", "pictures", "notes"],
    spawn_fn: || Box::new(DataWidget::default()),
};
inventory::submit!(DATA_INFO);

/// Whether `widget` is the list of the Data page.
pub fn is_data(widget: &dyn Widget) -> bool {
    widget.base_title() == DATA_INFO.base_title
}

/// The page in a tile. Its place, grouping, order and folds are saved; what it lists is read again at each start.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DataWidget {
    look: Look,
    #[serde(skip)]
    panel: Option<DataPanel>,
    #[serde(skip)]
    in_front: Option<SessionInFront>,
    #[serde(skip)]
    home: sw_panels::Home,
}

#[typetag::serde]
impl Widget for DataWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.panel = sw_panels::api(cx, &self.home).map(|api| {
            let mut panel = DataPanel::new(api);
            if let Some(commands) = sw_panels::commands(cx) {
                panel = panel.making_again(Arc::new(move |path| commands.derived_again(path)));
            }
            panel.look = self.look.clone();
            panel.arrange();
            panel
        });
        self.in_front = sw_panels::commands(cx).map(|commands| Box::new(move || commands.focused()) as SessionInFront);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        DATA_INFO.base_title
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        if let (Some(panel), Some(in_front)) = (&mut self.panel, &self.in_front)
            && let Some(made) = wish::take_made(ui.ctx(), in_front())
        {
            panel.show_entry(made);
        }
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), DataPanel::ui);
        let Some(panel) = &mut self.panel else { return };
        if self.look != panel.look {
            self.look = panel.look.clone();
        }
        if let (Some(wish), Some(in_front)) = (panel.take_wish(), &self.in_front) {
            wish::tell(ui.ctx(), in_front(), wish);
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "What the project keeps beside its recordings: tables, pictures, files, scripts, notes and settings.".to_owned(),
            stats: self.panel.iter().map(|panel| ("entries".to_owned(), panel.entries().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
