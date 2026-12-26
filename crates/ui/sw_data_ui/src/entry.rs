//! An entry of the project, or of another place, in a tile beside the list: a table as its plot over its rows, a grid as its map, a file in its viewer
//! (DATA-1).
//!
//! The tile holds a path, not a table. What lies there is opened off the frame and looked at again with each change of the
//! project's data: rows that came are taken in, and a table that took the place of another is shown in its place.

mod kept;

use crate::finder::Place;
use crate::map::MapView;
use crate::open::{OpenFile, OpenGrid, OpenTable, name_of};
use crate::reading::Reader;
use crate::table::TableTile;
use crate::viewers::FileView;
use egui::{Id, Ui, WidgetText};
use eventfull_core::{BlobRef, RunId};
use eventfull_dataset::{GridSource, OpenDataset, StoredCells, StoredRows, TableSource as _, TableState};
use eventfull_store::Store;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, WidgetSourceOwned};
use sw_api::sw_data_api::{DataError, PathError};
use sw_api::sw_session_api::ChangeKind;
use sw_chart_board::{Board, ChartTile, TableSpec};
use sw_chart_tables::TableChart;
use sw_data::files::{Elsewhere, FileKey, Reads};
use sw_panels::{Api, Changes, Failed, WidgetKind};
use ve_basics::calls::Feed;
use ve_theme::props::hint;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// The tile's kind in a layout.
const ENTRY: &str = sw_chart_tables::ENTRY_VIEW;
/// The tab's title while the tile has no entry.
const TITLE: &str = "Data entry";
/// How soon a look that failed is made again.
const AGAIN: Millis<u32> = Millis::new(3_000);
/// How soon a table that grows is looked at again when nothing tells of its rows.
const GROWS: Millis<u32> = Millis::new(1_000);

inventory::submit!(WidgetKind {
    kind: ENTRY,
    about: "A table, a grid or a file of the project, in its plot and rows, its map or its viewer",
    traits: &[],
    spawn: |source| Box::new(EntryWidget::on(source)),
});

/// Tells the store of the project in front, and a number that moves when that is another one.
pub struct InFront {
    /// Its store.
    pub store: Box<dyn Fn() -> Arc<Store> + Send>,
    /// How many times it was another one.
    pub moves: Box<dyn Fn() -> u64 + Send>,
}

/// Finds an entry of another place than the project; it may wait for a disk.
pub type FindElsewhere = Arc<dyn Fn(&DataRefOwned) -> Result<Elsewhere, DataError> + Send + Sync>;

/// What lies at a path, opened.
#[derive(Clone)]
enum Opened {
    Table(Arc<StoredRows>),
    Grid(Vec<Arc<StoredCells>>),
    File(OpenFile),
}

/// An entry that was opened: from which store, and the runs that its path named then.
#[derive(Clone)]
struct Held {
    /// Of a file of a folder: none.
    store: std::sync::Weak<Store>,
    /// The project of another place, which only this holds open.
    #[expect(dead_code, reason = "it is held, so that the project stays open, and never read")]
    keeps: Option<Arc<Store>>,
    /// What a file of a folder is known by.
    key: Option<FileKey>,
    runs: Vec<RunId>,
    /// The bytes, where it is a file.
    blob: Option<BlobRef>,
    opened: Opened,
}

/// What a look at the path found.
enum Look {
    /// The entry held, its new rows taken in.
    Same(Held),
    Other(Held),
    /// Nothing lies there.
    Gone,
}

/// Looks at the entry `at` of another place, which `find` finds, where `held` was opened before. It reads the disk.
fn look_elsewhere(find: &FindElsewhere, reads: &Arc<Reads>, at: &DataRefOwned, held: Option<Held>) -> Result<Look, Failed> {
    use PathError::{NoPlace, NothingThere};
    let failed = |error: DataError| Failed::new(error.to_string());
    let source = match find(at) {
        Ok(Elsewhere::Stored { store, path }) => {
            return Ok(match look(&store, reads, (&at.place, &path), held)? {
                Look::Other(held) => Look::Other(Held { keeps: Some(store), ..held }),
                look => look,
            });
        }
        Ok(Elsewhere::File(source)) => source,
        Err(DataError::Path { why: NothingThere | NoPlace }) => return Ok(Look::Gone),
        Err(error) => return Err(failed(error)),
    };
    let key = Some(source.key());
    if let Some(held) = held.filter(|held| held.key == key) {
        return Ok(Look::Same(held));
    }
    let file = kept::of_place(source, reads, at).map_err(failed)?;
    Ok(Look::Other(Held {
        store: std::sync::Weak::new(),
        keeps: None,
        key,
        runs: Vec::new(),
        blob: None,
        opened: Opened::File(file),
    }))
}

/// Looks at `path` of `store`, the project of `place`, where `held` was opened before. It reads the disk.
fn look(store: &Arc<Store>, reads: &Arc<Reads>, (place, path): (&DataPlaceOwned, &str), held: Option<Held>) -> Result<Look, Failed> {
    let Some(value) = store.path_value(path) else {
        return Ok(Look::Gone);
    };
    let blob = kept::blob_of(&value);
    if let Some(held) = held
        && core::ptr::eq(held.store.as_ptr(), Arc::as_ptr(store))
        && held.runs == value.runs
        && held.blob == blob
    {
        if let Opened::Table(rows) = &held.opened {
            rows.refresh(store).map_err(|error| Failed::new(error.to_string()))?;
        }
        return Ok(Look::Same(held));
    }
    let held = |opened| {
        Look::Other(Held {
            store: Arc::downgrade(store),
            keeps: None,
            key: None,
            runs: value.runs,
            blob,
            opened,
        })
    };
    if let Some(file) = kept::open(store, reads, (place, path)) {
        return Ok(held(Opened::File(file)));
    }
    let opened = match eventfull_dataset::open(store, path).map_err(|error| Failed::new(error.to_string()))? {
        OpenDataset::Table(rows) => Opened::Table(Arc::from(rows)),
        OpenDataset::Grid(quantities) => Opened::Grid(quantities.into_iter().map(Arc::new).collect()),
    };
    Ok(held(opened))
}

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
    at: DataRefOwned,
    reader: Reader,
    in_front: InFront,
    /// Finds the entry, where it is one of another place.
    elsewhere: Option<FindElsewhere>,
    /// What the parts of a file read last tell of the next.
    reads: Arc<Reads>,
    feed: Feed<Look, Failed, Changes>,
    /// The number of [`InFront::moves`] at the last look.
    moves: u64,
    held: Option<Held>,
    shown: Shown,
    failed: Option<String>,
    /// The chart in the place of the plot of a table, as [TableTile::chart] has it.
    chart: String,
    /// The tile as the commands `charts.set` and `charts.tiles` reach it, once it has a frame.
    tile: Option<Arc<ChartTile<TableSpec>>>,
}

impl EntryPanel {
    /// The entry at `path` of the project that `in_front` tells, followed through `api` and read through `reader`.
    pub fn new(api: Api, reader: Reader, in_front: InFront, path: DataPathOwned) -> Self {
        Self {
            at: DataRefOwned { place: DataPlaceOwned::Project, path },
            reader,
            moves: (in_front.moves)(),
            in_front,
            elsewhere: None,
            reads: Arc::default(),
            feed: sw_panels::following(api, |kind| matches!(kind, ChangeKind::Data)),
            held: None,
            shown: Shown::Opening,
            failed: None,
            chart: String::new(),
            tile: None,
        }
    }

    /// The tile of the entry at the same path of `place`, another than the project, which `find` finds. It is only read, and
    /// commands reach no chart of it.
    #[must_use]
    pub fn in_place(self, place: DataPlaceOwned, find: FindElsewhere) -> Self {
        Self {
            at: DataRefOwned { place, ..self.at },
            elsewhere: Some(find),
            ..self
        }
    }

    /// The same entry with the chart `json` in the place of its plot ([TableTile::set_chart]).
    #[must_use]
    pub fn with_chart(self, json: String) -> Self {
        Self { chart: json, ..self }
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
        if self.elsewhere.is_some() {
            return;
        }
        if self.tile.is_none() {
            let project = (self.in_front.store)().project().id();
            let at = self.chart.is_empty().then(|| (project, self.at.path.0.to_string()));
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
            Shown::Table(table) if self.failed.is_none() => {
                let project = self.held.as_ref().and_then(|held| held.store.upgrade()).map(|store| store.project().id());
                let told = project.zip(table.told());
                tile.show(told.map_or_else(sw_chart_board::Shown::default, |(project, (chart, told))| sw_chart_board::Shown {
                    chart: Some(TableSpec { project, chart }),
                    read: told.read,
                    problem: told.problem,
                }));
                return;
            }
            _ if self.failed.is_some() => self.failed.clone(),
            Shown::Gone => Some("the project has no table at this path any more".to_owned()),
            Shown::Grid(..) => Some("a grid lies at this path, not a table".to_owned()),
            Shown::File(..) => Some("a file lies at this path, not a table".to_owned()),
            Shown::Opening | Shown::Table(_) => None,
        };
        tile.show(sw_chart_board::Shown { read: None, problem: gone, ..tile.shown() });
    }

    /// A frame of the entry in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        self.entry(ui);
        self.tell();
    }

    fn entry(&mut self, ui: &mut Ui) {
        if let Some(why) = &self.failed {
            let name = name_of(&self.at);
            ve_theme::props::notice(ui, Tone::Crit, format!("{name} could not be read: {}", sw_panels::shown(why)));
        }
        match &mut self.shown {
            Shown::Opening if self.failed.is_some() => {}
            Shown::Opening => drop(hint(ui, "Opening…")),
            Shown::Gone => {
                let path = sw_panels::shown(&self.at.path.0);
                let place = Place::of(&self.at.place).unwrap_or_default().title();
                drop(hint(
                    ui,
                    format!("{place} has nothing at {path}. The tile shows it as soon as something lies there."),
                ));
            }
            Shown::Table(table) => {
                table.ui(ui);
                if table.chart() != self.chart {
                    table.chart().clone_into(&mut self.chart);
                }
            }
            Shown::File(file, link) => file_ui(ui, file, link),
            Shown::Grid(maps, at) => grid_ui(ui, maps, at),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let moves = (self.in_front.moves)();
        if moves != self.moves {
            self.moves = moves;
            self.feed.read_within(ctx, core::time::Duration::ZERO);
        }
        let read = || {
            let (at, held, reads) = (self.at.clone(), self.held.clone(), Arc::clone(&self.reads));
            // taken in the frame: another project may be in front as the look runs
            let from = self.elsewhere.clone().ok_or_else(|| (self.in_front.store)());
            self.reader.once("data.look", move || match &from {
                Ok(find) => look_elsewhere(find, &reads, &at, held),
                Err(store) => look(store, &reads, (&at.place, at.path.0.as_str()), held),
            })
        };
        let looks: Vec<Look> = self.feed.poll(ctx, read).into_iter().filter_map(Result::ok).collect();
        for look in looks {
            self.failed = None;
            self.take(look);
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, AGAIN) {
            self.failed = Some(why);
        } else if let Some(Held { opened: Opened::Table(rows), .. }) = &self.held
            && rows.state() == TableState::Growing
        {
            self.feed.read_within(ctx, GROWS.into());
        }
    }

    fn take(&mut self, look: Look) {
        let held = match look {
            Look::Same(held) => {
                if let Shown::Table(table) = &mut self.shown {
                    table.look_again();
                }
                return self.held = Some(held);
            }
            Look::Gone => {
                (self.held, self.shown) = (None, Shown::Gone);
                return;
            }
            Look::Other(held) => held,
        };
        // a chart takes columns of other tables of the project in front alone
        let project = held.store.upgrade().filter(|_| self.elsewhere.is_none());
        self.shown = match (&held.opened, core::mem::replace(&mut self.shown, Shown::Opening)) {
            (Opened::Table(rows), shown) => {
                let table = OpenTable::new(self.at.clone(), rows.clone());
                Shown::Table(match shown {
                    Shown::Table(mut tile) => {
                        tile.set_table(self.reader.clone(), table, project.as_ref());
                        tile
                    }
                    _ => {
                        let tile = TableTile::new(self.reader.clone(), table);
                        let mut tile = Box::new(match &project {
                            Some(project) => tile.of_project(project),
                            None => tile,
                        });
                        tile.set_chart(&self.chart);
                        tile
                    }
                })
            }
            (Opened::File(file), _) => Shown::File(Box::new(FileView::new(self.reader.clone(), file.clone())), None),
            (Opened::Grid(quantities), _) => {
                let map = |cells: &Arc<StoredCells>| {
                    let name = sw_panels::shown_name(&cells.quantity().name);
                    (name, MapView::new(self.reader.clone(), OpenGrid::new(self.at.clone(), cells.clone())))
                };
                Shown::Grid(quantities.iter().map(map).collect(), 0)
            }
        };
        self.held = Some(held);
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
    #[serde(skip)]
    panel: Option<EntryPanel>,
    /// The open charts of tables, which commands set.
    #[serde(skip)]
    board: Option<Arc<Board<TableSpec>>>,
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

    /// Keeps the chart that the panel shows, for the layout.
    fn keep(&mut self) {
        if let Some(panel) = self.panel.as_ref().filter(|panel| panel.chart() != self.chart) {
            panel.chart().clone_into(&mut self.chart);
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
        let parts = self.at().zip(sw_panels::api(cx, &self.home)).zip(sw_panels::commands(cx));
        self.panel = parts.map(|((path, api), commands)| {
            let reader = Reader::new(api.runtime().clone(), commands.tasks());
            let counts = commands.clone();
            let find = commands.elsewhere();
            let in_front = InFront {
                store: Box::new(move || commands.captures().store().clone()),
                moves: Box::new(move || counts.stores()),
            };
            let panel = EntryPanel::new(api, reader, in_front, path).with_chart(self.chart.clone());
            if self.place == Place::Project {
                EntryPanel { tile, ..panel }
            } else {
                panel.in_place(self.place.asked(), find)
            }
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
        let name = name_of(&panel.at);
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
        self.keep();
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "One entry of the project, of this PC or of an attached place: a table with its plot and its rows, a grid with its map, or a file in its viewer.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
