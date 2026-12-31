//! The page as a widget of the app's tiles.

use super::DataPanel;
use super::details::Tells;
use crate::finder::Look;
use crate::module_menu::ModuleMenu;
use crate::wish::{self, SessionInFront};
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_panels::inspected::{self, Details};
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

/// The page as its widget and the Inspector of the window share it: each locks it while it draws its part.
type SharedPanel = Arc<Mutex<DataPanel>>;

fn locked(panel: &SharedPanel) -> MutexGuard<'_, DataPanel> {
    panel.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives the Inspector beside the page, where the window has one, what is known of the entry picked, and tells it what was done.
fn inspect(ctx: &egui::Context, panel: &SharedPanel) {
    let (has_details, tells) = {
        let mut panel = locked(panel);
        (panel.has_details(), panel.take_tells())
    };
    let details: Details = panel.clone();
    if has_details {
        inspected::offer(ctx, &details);
    }
    match tells {
        Some(Tells::Picked) => inspected::pick(ctx, &details),
        Some(Tells::Needed) => inspected::open(ctx, &details),
        None => {}
    }
}

/// The page in a tile. Its place, grouping, order and folds are saved; what it lists is read again at each start.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DataWidget {
    look: Look,
    #[serde(skip)]
    panel: Option<SharedPanel>,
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
                let entries = commands.clone();
                panel = panel
                    .making_again(Arc::new(move |path| commands.derived_again(path)))
                    .with_entries(ModuleMenu::new(move || entries.module_entries()));
            }
            panel.look = self.look.clone();
            panel.arrange();
            Arc::new(Mutex::new(panel))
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
        if let (Some(panel), Some(in_front)) = (&self.panel, &self.in_front)
            && let Some(made) = wish::take_made(ui.ctx(), in_front())
        {
            locked(panel).show_entry(made);
        }
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), |panel, ui| locked(panel).ui(ui));
        let Some(panel) = &self.panel else { return };
        inspect(ui.ctx(), panel);
        let mut panel = locked(panel);
        if self.look != panel.look {
            self.look = panel.look.clone();
        }
        let wish = panel.take_wish();
        if let (Some(wish), Some(in_front)) = (wish, &self.in_front) {
            wish::tell(ui.ctx(), in_front(), wish);
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "What the project keeps beside its recordings: tables, pictures, files, scripts, notes and settings.".to_owned(),
            stats: self.panel.iter().map(|panel| ("entries".to_owned(), locked(panel).entries().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
