//! The panel of a recipe in a tile (DATA-20).

use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{DataPathOwned, SessionId};
use sw_panels::WidgetKind;
use sw_recipe_ui::RecipePanel;
use ve_theme::UiExt as _;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};
use ww_api::prelude::MaxLen;

/// The tile's kind in a layout.
const RECIPE: &str = "data-recipe";
/// The tab's title while the tile has no entry.
const TITLE: &str = "Recipe";

inventory::submit!(WidgetKind {
    kind: RECIPE,
    about: "A recipe of the project: its steps in order, on or off, with their settings and what each found",
    traits: &[],
    spawn: |_source| Box::new(RecipeWidget::default()),
});

/// Tells the session in front in a window.
type Session = Box<dyn Fn() -> SessionId + Send>;

/// The recipe at a path of the project, or the one of the table there. The layout keeps the path alone: nothing runs when it
/// opens again.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RecipeWidget {
    path: Option<String>,
    #[serde(skip)]
    panel: Option<RecipePanel>,
    /// Tells the session in front in the tile's window.
    #[serde(skip)]
    session: Option<Session>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl RecipeWidget {
    /// A tile of the recipe at `path`, or of the one of the table there.
    #[must_use]
    pub fn of(path: &DataPathOwned) -> Self {
        Self { path: Some(path.0.to_string()), ..Self::default() }
    }

    fn made(&self, cx: &Context) -> Option<RecipePanel> {
        let path = DataPathOwned(MaxLen::new(self.path.clone()?).ok()?);
        let api = sw_panels::api(cx, &self.home)?;
        let commands = sw_panels::commands(cx)?;
        Some(RecipePanel::new(api, move || commands.modules_in_use().steps, path))
    }
}

#[typetag::serde]
impl Widget for RecipeWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.panel = self.made(cx);
        self.session = sw_panels::commands(cx).map(|commands| Box::new(move || commands.focused()) as Session);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        let name = |path: &String| sw_panels::shown(path.rsplit('/').next().unwrap_or(path));
        self.path
            .as_ref()
            .map_or_else(|| TITLE.to_owned(), |path| format!("{TITLE}: {}", name(path)))
            .into()
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        if self.path.is_none() {
            sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
            ui.muted_label("Open a recipe on the Data page, or choose Steps, then Several steps, at a table");
            return;
        }
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), RecipePanel::ui);
        let kept = self.panel.as_mut().and_then(RecipePanel::take_kept);
        if let (Some(path), Some(session)) = (kept, &self.session) {
            crate::show_entry(ui.ctx(), session(), path);
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "A recipe: its steps in order, each on or off with its settings and what it found, to try, run and keep.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
