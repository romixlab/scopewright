//! An entry of the project in a tile beside the list: a table as its plot over its rows, a grid as its map, a file in its viewer
//! (DATA-1).
//!
//! The tile holds a path, not a table. What lies there is opened off the frame and looked at again with each change of the
//! project's data: rows that came are taken in, and a table that took the place of another is shown in its place.

use crate::followed::{Followed, InFront, Look, Opened};
use crate::map::MapView;
use crate::open::{OpenGrid, OpenTable, name_of};
use crate::reading::Reader;
use crate::table::TableTile;
use crate::viewers::FileView;
use egui::{Id, Ui, WidgetText};
use eventfull_dataset::{GridSource, StoredCells};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use sw_api::sw_api_types::DataPathOwned;
use sw_panels::{Api, WidgetKind};
use ve_theme::props::hint;
use ve_theme::{ActionButton, Tip, UiExt as _};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};
use ww_api::prelude::MaxLen;

/// The tile's kind in a layout.
const ENTRY: &str = "data-entry";
/// The tab's title while the tile has no entry.
const TITLE: &str = "Data entry";

inventory::submit!(WidgetKind {
    kind: ENTRY,
    about: "A table, a grid or a file of the project, in its plot and rows, its map or its viewer",
    traits: &[],
    spawn: |_source| Box::new(EntryWidget::default()),
});

/// What the tile shows.
enum Shown {
    Opening,
    Gone,
    Table(Box<TableTile>),
    /// A map per quantity of the grid, by its name, and which of them shows.
    Grid(Vec<(String, MapView)>, usize),
    /// A file, and the address of the link clicked in it last.
    File(Box<FileView>, Option<String>),
}

/// The entry at one path of the project in front.
pub struct EntryPanel {
    followed: Followed,
    reader: Reader,
    shown: Shown,
}

impl EntryPanel {
    /// The entry at `path` of the project that `in_front` tells, followed through `api` and read through `reader`.
    pub fn new(api: Api, reader: Reader, in_front: InFront, path: DataPathOwned) -> Self {
        Self {
            followed: Followed::new(api, reader.clone(), in_front, path),
            reader,
            shown: Shown::Opening,
        }
    }

    /// A frame of the entry in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        for look in self.followed.poll(ui.ctx()) {
            self.take(look);
        }
        self.followed.failed_ui(ui);
        match &mut self.shown {
            Shown::Opening if self.followed.has_failed() => {}
            Shown::Opening => drop(hint(ui, "Opening…")),
            Shown::Gone => self.followed.gone_ui(ui),
            Shown::Table(table) => table.ui(ui),
            Shown::File(file, link) => file_ui(ui, file, link),
            Shown::Grid(maps, at) => {
                if maps.len() > 1 {
                    ui.horizontal_wrapped(|ui| {
                        for (number, (name, _)) in maps.iter().enumerate() {
                            let tab = ui.selectable_label(*at == number, name.as_str());
                            let is_clicked = tab.clicked();
                            Tip::new(name.as_str()).text("Shows the map of this quantity").show(tab);
                            if is_clicked {
                                *at = number;
                            }
                        }
                    });
                }
                match maps.get_mut(*at) {
                    Some((_, map)) => map.ui(ui),
                    None => drop(hint(ui, "This grid holds no quantity.")),
                }
            }
        }
    }

    fn take(&mut self, look: Look) {
        let at = self.followed.at().clone();
        let opened = match look {
            Look::Gone => {
                self.shown = Shown::Gone;
                return;
            }
            Look::Other(opened) => opened,
        };
        self.shown = match (opened, core::mem::replace(&mut self.shown, Shown::Opening)) {
            (Opened::Table(rows), shown) => {
                let table = OpenTable::new(at, rows);
                Shown::Table(match shown {
                    Shown::Table(mut tile) => {
                        tile.set_table(self.reader.clone(), table);
                        tile
                    }
                    _ => Box::new(TableTile::new(self.reader.clone(), table)),
                })
            }
            (Opened::File(file), _) => Shown::File(Box::new(FileView::new(self.reader.clone(), file)), None),
            (Opened::Grid(quantities), _) => {
                let map = |cells: &Arc<StoredCells>| {
                    let name = sw_panels::shown_name(&cells.quantity().name);
                    (name, MapView::new(self.reader.clone(), OpenGrid::new(at.clone(), cells.clone())))
                };
                Shown::Grid(quantities.iter().map(map).collect(), 0)
            }
        };
    }
}

/// Draws `file`. A link clicked in a note opens nothing: its address is shown, to be copied by whoever wants it.
fn file_ui(ui: &mut Ui, file: &mut FileView, link: &mut Option<String>) {
    if let Some(clicked) = file.take_link() {
        *link = Some(clicked);
    }
    if let Some(address) = link.clone() {
        ui.horizontal_wrapped(|ui| {
            ui.muted_label("The link leads to");
            ui.label(sw_panels::shown(&address));
            if ui
                .add(ActionButton::new("Copy the address", "Puts it on the clipboard; nothing is opened"))
                .clicked()
            {
                ui.ctx().copy_text(address);
            }
            if ui.add(ActionButton::new("Hide the link", "Takes this line away")).clicked() {
                *link = None;
            }
        });
    }
    file.ui(ui);
}

/// An entry in a tile. The layout keeps its path, never what lies there.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EntryWidget {
    path: Option<String>,
    #[serde(skip)]
    panel: Option<EntryPanel>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl EntryWidget {
    /// A tile of the entry at `path`.
    #[must_use]
    pub fn of(path: &DataPathOwned) -> Self {
        Self { path: Some(path.0.to_string()), ..Self::default() }
    }

    fn at(&self) -> Option<DataPathOwned> {
        Some(DataPathOwned(MaxLen::new(self.path.clone()?).ok()?))
    }
}

#[typetag::serde]
impl Widget for EntryWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.panel = self.at().and_then(|path| {
            let api = sw_panels::api(cx, &self.home)?;
            let reader = Reader::new(api.runtime().clone(), sw_panels::commands(cx)?.tasks());
            Some(EntryPanel::new(api, reader, InFront::of(cx)?, path))
        });
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        self.panel.as_ref().map_or_else(|| TITLE.to_owned(), |panel| name_of(panel.followed.at())).into()
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        if self.path.is_none() {
            sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
            ui.muted_label("Double-click an entry on the Data page to open it in a tile");
            return;
        }
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), EntryPanel::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "One entry of the project: a table with its plot and its rows, a grid with its map, or a file in its viewer.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
