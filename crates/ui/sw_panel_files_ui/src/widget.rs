//! The tile of a panel file as a widget: what the layout keeps of it.

use crate::seats::Opening;
use crate::tile::{Face, FileTile};
use crate::view::Chosen;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, WidgetSourceOwned};
use sw_panel_files::file::name_of;
use sw_panels::{Home, LaneLooks, WidgetKind, tile};
use ve_theme::Tone;
use ve_theme::props::notice;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};
use ww_api::prelude::MaxLen;

/// The tile's kind in a layout.
pub const PANEL_FILE: &str = "panel-file";
/// What the tile is, as its frame and the list of kinds tell.
const ABOUT: &str = "A panel of the project: its file draws values and controls of devices and settings of the project.";

inventory::submit!(WidgetKind {
    kind: PANEL_FILE,
    about: ABOUT,
    traits: &[],
    spawn: |source| Box::new(PanelFileWidget::on(source)),
});

/// A panel file in a tile. The layout keeps its path and what the person chose, never the panel.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelFileWidget {
    path: Option<String>,
    face: Face,
    chosen: Chosen,
    /// How the person wants the small lanes.
    #[serde(skip_serializing_if = "LaneLooks::is_empty")]
    lanes: LaneLooks,
    #[serde(skip)]
    tile: Option<FileTile>,
    #[serde(skip)]
    home: Home,
}

impl PanelFileWidget {
    /// A tile of the panel whose file is at `path` of the project.
    #[must_use]
    pub fn of(path: &DataPathOwned) -> Self {
        Self { path: Some(path.0.to_string()), ..Self::default() }
    }

    /// A tile of the file that `source` names; one without a file where it names none.
    fn on(source: Option<&WidgetSourceOwned>) -> Self {
        match source {
            Some(WidgetSourceOwned::Data(DataRefOwned { place: DataPlaceOwned::Project, path })) => Self::of(path),
            _ => Self::default(),
        }
    }

    fn at(&self) -> Option<DataPathOwned> {
        Some(DataPathOwned(MaxLen::new(self.path.clone()?).ok()?))
    }
}

#[typetag::serde]
impl Widget for PanelFileWidget {
    fn init(&mut self, cx: &Context) {
        self.home = Home::of(cx);
        self.tile = self.at().and_then(|path| FileTile::open(cx, &self.home, path));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        "Panel"
    }

    fn widget_text(&self) -> WidgetText {
        let title = self.tile.as_ref().and_then(FileTile::title);
        let name = title.or_else(|| self.path.as_deref().and_then(name_of));
        name.map_or_else(|| self.base_title().into(), |name| sw_panels::shown(name).into())
    }

    fn ui(&mut self, ui: &mut Ui, cx: &Context, _id: Id) {
        tile::tell(ui, self, tile::Is::Panel);
        if self.path.is_none() {
            notice(ui, Tone::Crit, "This tile names no file: open one of panels/ on the Data page.");
            return;
        }
        let Self { tile, home, lanes, face, chosen, .. } = self;
        let opening = Opening { cx, home, looks: lanes };
        sw_panels::show(tile.as_mut(), ui, |tile, ui| tile.ui(ui, &opening, (face, chosen)));
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: ABOUT.to_owned(),
            // a question at the foot scrolls into view as it comes
            scroll: egui::Vec2b::new(false, true),
            ..FrameSpec::default()
        }
    }
}
