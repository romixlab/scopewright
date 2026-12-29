//! The panel that runs a recipe on many tables, in a tile (DATA-20).

use crate::entry_tile::{self, EntryTile};
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{DataPathOwned, SessionId};
use sw_panels::WidgetKind;
use sw_recipe_ui::SeriesPanel;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};
use ww_api::prelude::MaxLen;

/// The tile's kind in a layout.
const SERIES: &str = "data-series";
/// The tab's title.
const TITLE: &str = "Recipe on each";

inventory::submit!(WidgetKind {
    kind: SERIES,
    about: "A recipe on many tables of the project, each by itself, and one table with a row for each: its bands with their errors",
    traits: &[],
    spawn: |_source| Box::new(SeriesWidget::default()),
});

/// Tells the session in front in a window.
type Session = Box<dyn Fn() -> SessionId + Send>;

/// A recipe to run on each of these tables of the project. The layout keeps their paths alone: nothing runs when it opens
/// again.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SeriesWidget {
    paths: Vec<String>,
    #[serde(skip)]
    panel: Option<SeriesPanel>,
    /// Tells the session in front in the tile's window.
    #[serde(skip)]
    session: Option<Session>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl SeriesWidget {
    /// A tile that runs a recipe on each of the tables at `paths`.
    #[must_use]
    pub fn of(paths: &[DataPathOwned]) -> Self {
        let paths = paths.iter().map(|path| path.0.to_string()).collect();
        Self { paths, ..Self::default() }
    }

    fn made(&self, cx: &Context) -> Option<SeriesPanel> {
        if self.paths.is_empty() {
            return None;
        }
        let paths = self.paths.iter().filter_map(|path| MaxLen::new(path.clone()).ok().map(DataPathOwned)).collect();
        let api = sw_panels::api(cx, &self.home)?;
        let commands = sw_panels::commands(cx)?;
        Some(SeriesPanel::new(api, move || commands.modules_in_use().steps, paths))
    }
}

impl EntryTile for SeriesWidget {
    type Panel = SeriesPanel;
    const EMPTY: &'static str = "Pick several tables on the Data page, then choose Run a recipe on each";
    const DRAW: fn(&mut SeriesPanel, &mut Ui) = SeriesPanel::ui;
    const TAKE_KEPT: fn(&mut SeriesPanel) -> Option<DataPathOwned> = SeriesPanel::take_kept;

    fn has_entry(&self) -> bool {
        !self.paths.is_empty()
    }

    fn panel(&mut self) -> Option<&mut SeriesPanel> {
        self.panel.as_mut()
    }

    fn session(&self) -> Option<SessionId> {
        self.session.as_ref().map(|session| session())
    }
}

#[typetag::serde]
impl Widget for SeriesWidget {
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
        TITLE.into()
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        entry_tile::ui(self, ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "A recipe run on each of many tables, with one progress and a stop, and one summary with a row for each.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
