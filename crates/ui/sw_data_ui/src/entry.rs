//! An entry of the project, or of another place, in a tile beside the list: a table as its plot over its rows, a grid as its map, a file in its viewer
//! (DATA-1).
//!
//! The tile holds a path, not a table. What lies there is opened off the frame and looked at again with each change of the
//! project's data: rows that came are taken in, and a table that took the place of another is shown in its place.

#[cfg(not(target_arch = "wasm32"))]
mod exporting;

use crate::finder::Place;
use crate::followed::{FindElsewhere, Followed, InFront, Look, Opened};
use crate::map::MapView;
use crate::module_menu::{self, ModuleMenu};
use crate::moment::{Moments, RowTimes};
use crate::open::{OpenGrid, OpenTable, name_of};
use crate::reading::Reader;
use crate::steps_menu::StepsMenu;
use crate::table::TableTile;
use crate::viewers::FileView;
use crate::wish::{self, DataWish, SessionInFront, TimelineWish};
use egui::{Id, Ui, WidgetText};
use eventfull_dataset::{GridSource, StoredCells};
#[cfg(not(target_arch = "wasm32"))]
use exporting::Exports;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, WidgetSourceOwned};
use sw_chart_board::{Board, ChartTile, TableSpec};
use sw_chart_tables::TableChart;
#[cfg(not(target_arch = "wasm32"))]
use sw_export_ui::First;
use sw_panels::{Api, WidgetKind};
use ve_theme::props::hint;
use ve_theme::{ActionButton, Tip, UiExt as _};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};
use ww_api::prelude::MaxLen;

/// The tile's kind in a layout.
const ENTRY: &str = sw_chart_tables::ENTRY_VIEW;
/// The tab's title while the tile has no entry.
const TITLE: &str = "Data entry";

inventory::submit!(WidgetKind {
    kind: ENTRY,
    about: "A table, a grid or a file of the project, in its plot and rows, its map or its viewer",
    traits: &[],
    spawn: |source| Box::new(EntryWidget::on(source)),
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

/// The map of one quantity of a grid, `at` of `maps`, under a tab for each.
fn grid_ui(ui: &mut Ui, maps: &mut [(String, MapView)], at: &mut usize) {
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

/// The entry at one path of the project in front, or of another place.
pub struct EntryPanel {
    followed: Followed,
    reader: Reader,
    shown: Shown,
    /// The chart in the place of the plot of a table, as [TableTile::chart] has it.
    chart: String,
    /// The plot of a table, as [TableTile::plot_kept] has it.
    plot: String,
    /// The menu of the steps for a table; none where nothing runs on it.
    steps: Option<StepsMenu>,
    /// The tile as the commands `charts.set` and `charts.tiles` reach it, once it has a frame.
    tile: Option<Arc<ChartTile<TableSpec>>>,
    #[cfg(not(target_arch = "wasm32"))]
    exports: Exports,
    moments: Moments,
    /// Transient: when the rows picked last are, until the app takes it.
    times: Option<RowTimes>,
}

impl EntryPanel {
    /// The entry at `path` of the project that `in_front` tells, followed through `api` and read through `reader`.
    pub fn new(api: Api, reader: Reader, in_front: InFront, path: DataPathOwned) -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            exports: Exports::new(api.clone()),
            followed: Followed::new(api, reader.clone(), in_front, path),
            moments: Moments::new(reader.clone()),
            times: None,
            reader,
            shown: Shown::Opening,
            chart: String::new(),
            plot: String::new(),
            steps: None,
            tile: None,
        }
    }

    /// The same entry with the menu `steps` where it is a table.
    #[must_use]
    pub fn with_steps(self, steps: StepsMenu) -> Self {
        Self { steps: Some(steps), ..self }
    }

    /// What was chosen in the menu of the steps since the last call, as the app is asked for it.
    pub fn take_wish(&mut self) -> Option<DataWish> {
        let Shown::Table(table) = &mut self.shown else { return None };
        let path = self.followed.at().path.clone();
        table.take_step().map(|chosen| module_menu::wish(path, chosen))
    }

    /// The tile of the entry at the same path of `place`, another than the project, which `find` finds. It is only read, and
    /// commands reach no chart of it.
    #[must_use]
    pub fn in_place(self, place: DataPlaceOwned, find: FindElsewhere) -> Self {
        Self { followed: self.followed.in_place(place, find), ..self }
    }

    /// The same entry in the window `home`, whose GPU draws the pictures of an export.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub(crate) fn at_home(mut self, home: sw_panels::Home) -> Self {
        self.exports.sit(home);
        self
    }

    /// The same entry with the chart `json` in the place of its plot ([TableTile::set_chart]).
    #[must_use]
    pub fn with_chart(self, json: String) -> Self {
        Self { chart: json, ..self }
    }

    /// The same entry with the plot `json` that [Self::plot] gave.
    #[must_use]
    pub fn with_plot(self, json: String) -> Self {
        Self { plot: json, ..self }
    }

    /// The plot of the table with its curves, axes, scales and shifts, to be saved; empty for the one it opens with.
    pub fn plot(&self) -> &str {
        &self.plot
    }

    /// The chart in the place of the plot, to be saved; empty while the plot shows.
    pub fn chart(&self) -> &str {
        &self.chart
    }

    /// Shows the chart `json` in the place of the plot, as [TableTile::set_chart] does.
    pub fn set_chart(&mut self, json: String) {
        if let Shown::Table(table) = &mut self.shown {
            table.set_chart(&json);
        }
        self.chart = json;
    }

    /// Takes the chart that a command left on `board` for this tile, or wants it to show; call it before every frame, also in
    /// a tab behind.
    pub fn follow(&mut self, board: &Board<TableSpec>) {
        if self.followed.is_elsewhere() {
            return;
        }
        if self.tile.is_none() {
            let project = self.followed.store().project().id();
            let at = self.chart.is_empty().then(|| (project, self.followed.at().path.0.to_string()));
            let (tile, left) = board.open(at);
            if let Some(left) = left {
                self.set_chart(left.chart.json());
            }
            // it can be told and set before the table is there
            let chart = TableChart::read(&self.chart).ok().map(|chart| TableSpec { project, chart });
            tile.show(sw_chart_board::Shown { chart, ..sw_chart_board::Shown::default() });
            self.tile = Some(tile);
        }
        if let Some(wanted) = self.tile.as_ref().and_then(|tile| tile.take()) {
            self.set_chart(wanted.chart.json());
        }
    }

    /// Tells the commands which chart shows. One whose table is not there stays told, with the reason.
    fn tell(&self) {
        let Some(tile) = &self.tile else { return };
        let gone = match &self.shown {
            Shown::Table(table) if !self.followed.has_failed() => {
                let project = self.followed.opened_in().map(|store| store.project().id());
                let told = project.zip(table.told());
                tile.show(told.map_or_else(sw_chart_board::Shown::default, |(project, (chart, told))| sw_chart_board::Shown {
                    chart: Some(TableSpec { project, chart }),
                    read: told.read,
                    problem: told.problem,
                }));
                return;
            }
            _ if self.followed.has_failed() => self.followed.failed().map(str::to_owned),
            Shown::Gone => Some("the project has no table at this path any more".to_owned()),
            Shown::Grid(..) => Some("a grid lies at this path, not a table".to_owned()),
            Shown::File(..) => Some("a file lies at this path, not a table".to_owned()),
            Shown::Opening | Shown::Table(_) => None,
        };
        tile.show(sw_chart_board::Shown { read: None, problem: gone, ..tile.shown() });
    }

    /// A frame of the entry in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        for look in self.followed.poll(ui.ctx()) {
            self.take(look);
        }
        self.entry(ui);
        #[cfg(not(target_arch = "wasm32"))]
        self.export(ui.ctx());
        // the timeline shows the project in front, not another place
        if let Shown::Table(table) = &self.shown
            && !self.followed.is_elsewhere()
            && let Some(times) = self.moments.poll(ui.ctx(), table.table())
        {
            self.times = Some(times);
        }
        self.tell();
    }

    /// When the rows are that were picked in the table since the last call.
    pub fn take_times(&mut self) -> Option<RowTimes> {
        self.times.take()
    }

    /// Opens the export window where the tile's button or the Data page asks for it, and shows it.
    #[cfg(not(target_arch = "wasm32"))]
    fn export(&mut self, ctx: &egui::Context) {
        if !matches!(self.shown, Shown::Opening) {
            // asked for an entry that is no table any more, it opens nothing later either
            let told = if self.followed.is_elsewhere() {
                None
            } else {
                let project = || self.followed.store().project().id();
                wish::take_export(ctx, project, &self.followed.at().path)
            };
            if let Shown::Table(table) = &mut self.shown {
                let clicked = table.take_export().then_some(First::Track);
                if let Some(first) = told.or(clicked) {
                    self.exports.ask(ctx, (table, first), self.followed.at());
                }
            }
        }
        self.exports.show(ctx);
    }

    fn entry(&mut self, ui: &mut Ui) {
        self.followed.failed_ui(ui);
        match &mut self.shown {
            Shown::Opening if self.followed.has_failed() => {}
            Shown::Opening => drop(hint(ui, "Opening…")),
            Shown::Gone => self.followed.gone_ui(ui),
            Shown::Table(table) => {
                table.ui(ui);
                if table.chart() != self.chart {
                    table.chart().clone_into(&mut self.chart);
                }
                if table.plot_kept() != self.plot {
                    table.plot_kept().clone_into(&mut self.plot);
                }
            }
            Shown::File(file, link) => file_ui(ui, file, link),
            Shown::Grid(maps, at) => grid_ui(ui, maps, at),
        }
    }

    fn take(&mut self, look: Look) {
        let at = self.followed.at().clone();
        let opened = match look {
            Look::Same => {
                if let Shown::Table(table) = &mut self.shown {
                    table.look_again();
                }
                return;
            }
            Look::Gone => {
                self.shown = Shown::Gone;
                return;
            }
            Look::Other(opened) => opened,
        };
        // a chart takes columns of other tables of the project in front alone
        let project = self.followed.opened_in().filter(|_| !self.followed.is_elsewhere());
        self.shown = match (opened, core::mem::replace(&mut self.shown, Shown::Opening)) {
            (Opened::Table(rows), shown) => {
                let table = OpenTable::new(at, rows);
                Shown::Table(match shown {
                    Shown::Table(mut tile) => {
                        tile.set_table(self.reader.clone(), table, project.as_ref());
                        tile
                    }
                    _ => {
                        let tile = TableTile::new(self.reader.clone(), table).with_export();
                        let mut tile = Box::new(match &project {
                            Some(project) => tile.of_project(project),
                            None => tile,
                        });
                        if let Some(steps) = &self.steps {
                            tile = Box::new(tile.with_steps(steps.clone()));
                        }
                        tile.set_plot(&self.plot);
                        tile.set_chart(&self.chart);
                        tile
                    }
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

/// An entry in a tile. The layout keeps its place, its path and how a table is charted, never what lies there.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EntryWidget {
    place: Place,
    path: Option<String>,
    /// The chart in the place of the plot of a table: a document, empty for the plot (DATA-21).
    chart: String,
    /// The plot of a table with its curves, those of other tables too, its axes, scales and shifts: a document, empty for the
    /// one it opens with (DATA-5).
    plot: String,
    #[serde(skip)]
    panel: Option<EntryPanel>,
    /// The open charts of tables, which commands set.
    #[serde(skip)]
    board: Option<Arc<Board<TableSpec>>>,
    #[serde(skip)]
    session: Option<SessionInFront>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl EntryWidget {
    /// A tile of the entry at `path`.
    #[must_use]
    pub fn of(path: &DataPathOwned) -> Self {
        Self { path: Some(path.0.to_string()), ..Self::default() }
    }

    /// A tile of the entry `at`, of any place; `None` where this version does not know the place.
    #[must_use]
    pub fn in_place(at: &DataRefOwned) -> Option<Self> {
        Some(Self { place: Place::of(&at.place)?, ..Self::of(&at.path) })
    }

    /// A tile of the entry that `source` names, of the project; one without an entry where it names none.
    fn on(source: Option<&WidgetSourceOwned>) -> Self {
        match source {
            Some(WidgetSourceOwned::Data(DataRefOwned { place: DataPlaceOwned::Project, path })) => Self::of(path),
            _ => Self::default(),
        }
    }

    /// Keeps the chart and the plot that the panel shows, for the layout.
    fn keep(&mut self) {
        let Some(panel) = &self.panel else { return };
        for (shown, kept) in [(panel.chart(), &mut self.chart), (panel.plot(), &mut self.plot)] {
            if shown != kept.as_str() {
                shown.clone_into(kept);
            }
        }
    }

    fn at(&self) -> Option<DataPathOwned> {
        Some(DataPathOwned(MaxLen::new(self.path.clone()?).ok()?))
    }
}

#[typetag::serde]
impl Widget for EntryWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        // the same tile, in another window: a command knows it by its number
        let tile = self.panel.take().and_then(|panel| panel.tile);
        self.board = sw_panels::commands(cx).map(|commands| commands.table_board());
        self.session = sw_panels::commands(cx).map(|commands| Box::new(move || commands.focused()) as SessionInFront);
        self.panel = self.at().and_then(|path| {
            let commands = sw_panels::commands(cx)?;
            let api = sw_panels::api(cx, &self.home)?;
            let reader = Reader::new(api.runtime().clone(), commands.tasks());
            let panel = EntryPanel::new(api, reader, InFront::of(cx)?, path)
                .with_chart(self.chart.clone())
                .with_plot(self.plot.clone());
            #[cfg(not(target_arch = "wasm32"))]
            let panel = panel.at_home(self.home.clone());
            Some(if self.place == Place::Project {
                let (modules, entries) = (commands.clone(), commands.clone());
                let steps = StepsMenu::new(move || modules.modules_in_use().steps);
                let steps = steps.with_entries(ModuleMenu::new(move || entries.module_entries()));
                EntryPanel { tile, ..panel.with_steps(steps) }
            } else {
                panel.in_place(self.place.asked(), commands.elsewhere())
            })
        });
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn logic(&mut self, _cx: &Context) {
        if let Some((panel, board)) = self.panel.as_mut().zip(self.board.as_ref()) {
            panel.follow(board);
        }
        self.keep();
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        let Some(panel) = &self.panel else { return TITLE.into() };
        let name = name_of(panel.followed.at());
        match self.place {
            Place::Project => name.into(),
            _ => format!("{name} ({})", self.place.title()).into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        if self.path.is_none() {
            sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
            ui.muted_label("Double-click an entry on the Data page to open it in a tile");
            return;
        }
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), EntryPanel::ui);
        let times = self.panel.as_mut().and_then(EntryPanel::take_times);
        let times = times.map(|times| DataWish::OnTimeline(TimelineWish::Moments(times)));
        let wish = times.or_else(|| self.panel.as_mut().and_then(EntryPanel::take_wish));
        if let (Some(wish), Some(session)) = (wish, &self.session) {
            wish::tell(ui.ctx(), session(), wish);
        }
        self.keep();
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "One entry of the project, of this PC or of an attached place: a table with its plot and its rows, a grid with its map, or a file in its viewer.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
