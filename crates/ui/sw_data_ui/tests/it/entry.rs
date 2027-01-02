//! An entry of a project in a tile: opened from its store, followed as it grows, is replaced and goes.

use crate::bench::{PAGE, api, commands};
use crate::tiles::at;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_core::{Actor, ActorId, ClockKey, ClockOrigin, PathEditOwned, ProducerOwned, Rate, RemovePathOwned, RunRecordOwned, Tick};
use eventfull_dataset::{
    Axis, CellBox, Column, ColumnKind, Columns, Conditions, NewGrid, NewTable, Parts, Quantity, Role, RowIndex, TableWriter, Unit, Values,
    write_grid,
};
use eventfull_store::{CloseAs, RunOptions, Store, StoreOptions};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use sw_api::sw_api_types::{DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{DataError, PathError};
use sw_chart_board::{Board, TableSpec};
use sw_chart_tables::TableChart;
use sw_commands::SettledTasks;
use sw_data::files::{Elsewhere, FileWriter, TextFile};
use sw_data_ui::{Api, DataWish, EntryPanel, FindElsewhere, InFront, ModuleMenu, RowTimes, StepsMenu, export_entry};
use sw_module_menus::made;
use sw_modules::InUse;
use sw_plot_ui::{Picked, Reader};
use ve_basics::calls::im_promise::{Manual, Runtime, Settings as PromiseSettings, Wake};
use ww_si::Magnitude;
use ww_tape::{ClockNum, EventsDef, ItemsOwned, Segment, TrackDefOwned, TrackKindOwned, TrackNum, TrackRepeat};
use ww_version::{FullVersionOwned, VersionOwned};

pub(crate) const GAIN: &str = "data/gain";
pub(crate) const COLD: &str = "data/runs/cold";

/// A project, and how often a window was told that another one is in front.
pub(crate) struct Project {
    store: Arc<Store>,
    moves: Arc<AtomicU64>,
    _root: tempfile::TempDir,
}

fn by() -> Actor {
    Actor { id: ActorId(1), session: 0 }
}

pub(crate) fn record() -> RunRecordOwned {
    RunRecordOwned {
        producer: ProducerOwned {
            id: "test".into(),
            version: FullVersionOwned::new("sw_data_ui".into(), VersionOwned::new(0, 1, 0)),
            git_sha: String::new(),
        },
        settings: None,
        inputs: Vec::new(),
        covers: None,
        covers_parts: Vec::new(),
        application: None,
        aliases: Vec::new(),
    }
}

/// A block of rows from `from` on: each cell of both columns its number.
fn rows(from: u32, count: u32) -> Vec<Values> {
    let numbers = || Values::Numbers((from..from + count).map(f64::from).collect());
    vec![numbers(), numbers()]
}

impl Project {
    pub(crate) fn new() -> Self {
        let root = tempfile::tempdir().expect("scratch");
        let store = Store::open(&root.path().join("p.wwt"), StoreOptions::deterministic()).expect("a project");
        Self { store: Arc::new(store), moves: Arc::default(), _root: root }
    }

    /// A table of a level and a column named `second`, being written, with `count` rows.
    fn begin(&self, second: &str, count: u32) -> TableWriter {
        self.begin_at(GAIN, second, count)
    }

    /// [Self::begin] at `path`.
    fn begin_at(&self, path: &str, second: &str, count: u32) -> TableWriter {
        self.begin_of(path, vec![Column::number("level", "V"), Column::number(second, "dB")], count)
    }

    /// [Self::begin_at] with the second column in `unit`, over a level that was set: the plot lays it across.
    pub(crate) fn begin_over_level(&self, path: &str, (second, unit): (&str, &str), count: u32) -> TableWriter {
        let level = Column::number("level", "V").role(Role::Independent);
        self.begin_of(path, vec![level, Column::number(second, unit)], count)
    }

    /// A table of two `columns` at `path`, being written.
    fn begin_of(&self, path: &str, columns: Vec<Column>, count: u32) -> TableWriter {
        let columns = Columns::new(columns).expect("two columns");
        let new = NewTable {
            path: path.to_owned(),
            replace: true,
            columns,
            conditions: Conditions::default(),
            note: String::new(),
            by: by(),
            record: record(),
        };
        let mut writer = TableWriter::create(&self.store, new).expect("made");
        writer.append(rows(0, count)).expect("rows");
        writer
    }

    /// The tile of the entry at `path`.
    fn tile(&self, path: &str) -> Harness<'static, EntryPanel> {
        self.tile_on(path, &Arc::new(Board::default().beside()))
    }

    /// The tile of the entry at `path`, whose layout kept `plot`.
    pub(crate) fn tile_kept(&self, path: &str, plot: String) -> Harness<'static, EntryPanel> {
        self.tile_as(path, &Arc::new(Board::default().beside()), |panel| panel.with_plot(plot))
    }

    /// The tile of the entry at `path` of this PC, which `find` finds, beside this project.
    fn tile_of_pc(&self, path: &str, find: FindElsewhere) -> Harness<'static, EntryPanel> {
        self.tile_as(path, &Arc::new(Board::default().beside()), |panel| panel.in_place(DataPlaceOwned::Pc, find))
    }

    /// The tile of the entry at `path`, whose charts commands reach on `board`.
    fn tile_on(&self, path: &str, board: &Arc<Board<TableSpec>>) -> Harness<'static, EntryPanel> {
        self.tile_as(path, board, |panel| panel)
    }

    fn tile_as(
        &self,
        path: &str,
        board: &Arc<Board<TableSpec>>,
        made: impl FnOnce(EntryPanel) -> EntryPanel,
    ) -> Harness<'static, EntryPanel> {
        self.tile_by(api(), Arc::new(SettledTasks::new()), (path, board), made)
    }

    /// [Self::tile_as] whose commands are those of `api`, and whose reads run on `tasks`.
    fn tile_by(
        &self,
        (api, manual): (Api, Manual),
        tasks: Arc<SettledTasks>,
        (path, board): (&str, &Arc<Board<TableSpec>>),
        made: impl FnOnce(EntryPanel) -> EntryPanel,
    ) -> Harness<'static, EntryPanel> {
        let reader = Reader::new(api.runtime().clone(), tasks.clone());
        let (store, moves) = (Arc::clone(&self.store), Arc::clone(&self.moves));
        let in_front = InFront {
            store: Box::new(move || Arc::clone(&store)),
            moves: Box::new(move || moves.load(Ordering::Relaxed)),
        };
        let panel = made(EntryPanel::new(api, reader, in_front, at(path).path));
        let board = Arc::clone(board);
        let frame = move |panel: &mut EntryPanel, ui: &mut egui::Ui| {
            panel.follow(&board);
            panel.ui(ui);
        };
        let mut h = sw_ui_testkit::settled_with(PAGE, (manual, tasks), frame, panel);
        h.run_steps(8);
        h
    }

    /// Has the tile `h` look again.
    pub(crate) fn changed(&self, h: &mut Harness<'static, EntryPanel>) {
        self.moves.fetch_add(1, Ordering::Relaxed);
        h.run_steps(8);
    }

    /// A fit of the table at [GAIN], with `y` as what it is of.
    fn fit(&self, y: Value) -> TableSpec {
        let chart = json!({ "chart": 1, "kind": "fit", "data": { "table": GAIN }, "input": { "x": "level", "y": y } });
        let chart = TableChart::read(&chart.to_string()).expect("a chart");
        TableSpec { project: self.store.project().id(), chart }
    }

    fn remove(&self) {
        self.remove_at(GAIN);
    }

    pub(crate) fn remove_at(&self, path: &str) {
        let gone = PathEditOwned::Remove(RemovePathOwned { path: path.to_owned() });
        self.store.edit_paths(vec![gone]).expect("removed");
    }
}

/// Whether the tile says that its table has `rows` rows.
fn counts(h: &Harness<'static, EntryPanel>, rows: &str) -> bool {
    h.query_all_by_label_contains(rows).next().is_some()
}

#[test]
fn a_table_is_shown_as_it_grows_is_replaced_and_goes() {
    let project = Project::new();
    let mut writer = project.begin("gain", 3);
    let mut h = project.tile(GAIN);
    h.get_by_label("Chart and rows");
    assert!(counts(&h, "3 rows"));
    writer.append(rows(3, 2)).expect("rows");
    writer.finish().expect("whole");
    project.changed(&mut h);
    assert!(counts(&h, "5 rows"), "the rows that came are taken in");

    project.begin("loss", 7).finish().expect("whole");
    project.changed(&mut h);
    assert!(counts(&h, "7 rows"), "the table in its place is shown");

    project.remove();
    project.changed(&mut h);
    h.get_by_label_contains("has nothing at data/gain");
    project.begin("gain", 1).finish().expect("whole");
    project.changed(&mut h);
    assert!(counts(&h, "1 row"));
}

/// An events track without a type on clock `clock` of its run.
fn events_on(clock: u32) -> TrackDefOwned {
    TrackDefOwned {
        number: TrackNum::new(1),
        key: ww_tape::track_key(1, &[Segment::Name("acts")]),
        clock: ClockNum::new(clock),
        dimensions: Vec::new(),
        items: ItemsOwned::RawBytes,
        label: "acts".into(),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Events(EventsDef::INSTANTS),
        owner: [0; 32],
        relations: Vec::new(),
        defined_twice: false,
    }
}

/// Rows of a table with a time column lead to the timeline (DATA-7).
#[test]
fn the_rows_picked_say_when_they_are_and_those_without_a_time_do_not() {
    let project = Project::new();
    let clock = ClockKey(7);
    // a recording says what the clock is
    let mut recording = project.store.begin_run(&record(), RunOptions::deterministic()).expect("a run");
    let nanoseconds = Rate::new(Magnitude::pow10(9));
    let defined = eventfull_core::eventfull_time::Clock::with_tick_resolution(clock, ClockOrigin::Boot, nanoseconds, "session".into())
        .expect("a clock");
    let number = recording.add_clock(&defined).expect("defined");
    // the file keeps a clock with a track on it
    recording.add_events_track(&events_on(number)).expect("a track");
    recording.close(CloseAs::Closed).expect("closed");
    let columns = vec![Column::new("time", ColumnKind::Time(clock)), Column::number("level", "V")];
    let new = NewTable {
        path: GAIN.to_owned(),
        replace: true,
        columns: Columns::new(columns).expect("two columns"),
        conditions: Conditions::default(),
        note: String::new(),
        by: by(),
        record: record(),
    };
    let mut writer = TableWriter::create(&project.store, new).expect("made");
    let times = Values::Times(vec![Some(Tick(100)), Some(Tick(200)), Some(Tick(300)), None]);
    writer.append(vec![times, Values::Numbers(vec![1.0, 2.0, 3.0, 4.0])]).expect("rows");
    writer.finish().expect("whole");
    let mut h = project.tile(GAIN);
    let pick = |h: &mut Harness<'static, EntryPanel>, (first, end): (u64, u64)| {
        let mut picked = Picked::default();
        picked.add_rows(RowIndex::new(first)..RowIndex::new(end));
        picked.give(&h.ctx, &at(GAIN));
        h.run_steps(8);
        h.state_mut().take_times()
    };
    let when = |first, last| Some(RowTimes { clock, first: Tick(first), last: Tick(last) });
    assert_eq!(pick(&mut h, (1, 2)), when(200, 200));
    assert_eq!(pick(&mut h, (1, 2)), None, "the same rows lead there once");
    assert_eq!(pick(&mut h, (0, 3)), when(100, 300));
    assert_eq!(pick(&mut h, (3, 4)), None, "that row has no time");
}

/// The chart that the layout keeps with the tile (DATA-21).
#[test]
fn the_chart_of_a_table_stays_as_its_table_is_replaced_and_goes() {
    let project = Project::new();
    project.begin("gain", 5).finish().expect("whole");
    let mut h = project.tile(GAIN);
    assert_eq!(h.state().chart(), "");
    h.get_by_label("Chart").click();
    h.run_steps(4);
    h.get_by_label("Fit").click();
    h.run_steps(8);
    let saved = h.state().chart().to_owned();
    assert!(saved.contains(r#""kind":"fit""#), "{saved}");
    h.get_by_label("Fit of gain");

    project.remove();
    project.changed(&mut h);
    assert_eq!(h.state().chart(), saved);
    project.begin("gain", 7).finish().expect("whole");
    project.changed(&mut h);
    h.get_by_label("Fit of gain");
    assert_eq!(h.state().chart(), saved);
}

#[test]
fn a_command_leaves_a_chart_for_a_new_tile_and_sets_an_open_one() {
    let project = Project::new();
    project.begin("gain", 5).finish().expect("whole");
    project.begin_at(COLD, "gain", 5).finish().expect("whole");
    let board: Arc<Board<TableSpec>> = Arc::new(Board::default().beside());
    let left = project.fit(json!("gain"));
    let number = board.leave(left.clone());
    let elsewhere = project.tile_on(COLD, &board);
    assert_eq!(elsewhere.state().chart(), "", "it is of another table");

    let mut h = project.tile_on(GAIN, &board);
    h.get_by_label("Fit of gain");
    assert_eq!(h.state().chart(), left.chart.json());
    let tile = board.tiles().into_iter().find(|tile| tile.number() == number).expect("it took the number");
    let shown = tile.shown();
    assert_eq!((shown.chart, shown.problem), (Some(left), None));
    assert!(shown.read.is_some_and(|read| read["facts"].is_array()));

    let wrong = project.fit(json!("loss"));
    board.set(number, wrong.clone()).expect("it is open");
    h.run_steps(8);
    let shown = tile.shown();
    assert_eq!((shown.chart, shown.read), (Some(wrong), None));
    assert!(shown.problem.is_some_and(|why| why.starts_with("y: ")), "the input at fault is named");

    let cold = project.fit(json!({ "column": "gain", "table": COLD }));
    board.set(number, cold).expect("it is open");
    h.run_steps(8);
    assert_eq!(tile.shown().problem, None);
    assert!(tile.shown().read.is_some());

    h.get_by_label("Chart").click();
    h.run_steps(4);
    h.get_by_label("Plot of columns").click();
    h.run_steps(8);
    assert_eq!(tile.shown().chart, None, "the plot is no chart that a command has");
    drop(h);
    drop(tile);
    assert!(board.tiles().iter().all(|tile| tile.number() != number));
}

#[test]
fn columns_of_another_table_join_the_menus_and_go_with_it() {
    let project = Project::new();
    project.begin("gain", 5).finish().expect("whole");
    project.begin_at(COLD, "gain", 5).finish().expect("whole");
    let mut h = project.tile(GAIN);
    let press = |h: &mut Harness<'static, EntryPanel>, name: &str| {
        // the head of a column in the rows has the same words as its entry in a menu
        // the inputs scroll, and some stand below the edge
        h.get_by_role_and_label(egui::accesskit::Role::Button, name).scroll_to_me();
        h.run_steps(8);
        h.get_by_role_and_label(egui::accesskit::Role::Button, name).click();
        h.run_steps(8);
    };
    press(&mut h, "Chart");
    press(&mut h, "Fit");
    let x_and_y = |h: &Harness<'static, EntryPanel>| {
        let chart: Value = serde_json::from_str(h.state().chart()).expect("a document");
        (chart["input"]["x"].clone(), chart["input"]["y"].clone())
    };
    press(&mut h, "Add a table");
    press(&mut h, "runs/cold");
    press(&mut h, "Y");
    press(&mut h, "gain (dB) of runs/cold");
    assert_eq!(x_and_y(&h), (json!("level"), json!({ "column": "gain", "table": COLD })));
    assert!(h.query_by_label_contains("No chart.").is_none());
    assert!(h.get_by_label("Remove runs/cold").accesskit_node().is_disabled(), "an input takes a column of it");

    // the other table is replaced by one without the column
    project.begin_at(COLD, "loss", 5).finish().expect("whole");
    project.changed(&mut h);
    assert!(h.query_all_by_label_contains("No chart.").next().is_some());

    press(&mut h, "Y");
    press(&mut h, "gain (dB)");
    assert_eq!(x_and_y(&h).1, json!("gain"));
    press(&mut h, "Remove runs/cold");
    assert!(h.query_by_label("Remove runs/cold").is_none());
}

#[test]
fn a_grid_is_shown_as_the_map_of_one_quantity_at_a_time() {
    let project = Project::new();
    let axes = vec![
        Axis::regular("input", "V", 1.0, 0.5, 3).expect("an axis"),
        Axis::regular("load", "A", 1.0, 0.5, 2).expect("an axis"),
    ];
    let quantity = |name: &str| (Quantity { name: name.to_owned(), unit: Unit::none() }, Parts::default());
    let new = NewGrid {
        path: "data/map".to_owned(),
        replace: false,
        axes,
        quantities: vec![quantity("efficiency"), quantity("ripple")],
        conditions: Conditions::default(),
        note: String::new(),
        by: by(),
        record: record(),
    };
    let cells = |_: usize, part: &CellBox| Ok((0..part.count().get()).map(|n| n as f64).collect());
    write_grid(&project.store, new, cells).expect("written");
    let mut h = project.tile("data/map");
    h.get_by_label("ripple").click();
    h.run_steps(8);
    h.get_all_by_label_contains("ripple").nth(1).expect("the map names what it shows");
}

/// A note of the project in its viewer; the address of a link in it is shown and not opened. The bytes that take its place
/// are read anew.
#[test]
fn a_note_is_shown_and_its_links_are_told() {
    let project = Project::new();
    let keep = |text: &str, replace| {
        let mut file = FileWriter::begin(&project.store, "files/run.md", replace).expect("begun");
        file.write(text.as_bytes()).expect("written");
        file.finish(by(), None).expect("kept");
    };
    keep("# First run\n\nSee [the sheet](https://example.com/sheet).", false);
    let mut h = project.tile("files/run.md");
    h.run_steps(8);
    h.get_by_label_contains("First run");
    h.get_by_label("the sheet").click();
    h.run_steps(4);
    h.get_by_label("https://example.com/sheet");
    keep("# Second run", true);
    project.changed(&mut h);
    h.run_steps(8);
    h.get_by_label_contains("Second run");
}

/// An entry of this PC is found again with each look: it shows what lies there now, never the project's entry of that path, and
/// commands reach no chart of it (DATA-8).
#[test]
fn an_entry_of_another_place_is_shown_from_there() {
    let (project, pc) = (Project::new(), Project::new());
    project.begin("gain", 3).finish().expect("whole");
    pc.begin_at("data/kept", "loss", 7).finish().expect("whole");
    let stored = || Elsewhere::Stored { store: Arc::clone(&pc.store), path: "data/kept".to_owned() };
    let there = Arc::new(Mutex::new(Some(stored())));
    let finds = Arc::clone(&there);
    let find: FindElsewhere = Arc::new(move |asked: &DataRefOwned| {
        assert_eq!(asked.place, DataPlaceOwned::Pc);
        let found = finds.lock().expect("no test panicked").clone();
        found.ok_or(DataError::Path { why: PathError::NothingThere })
    });
    let mut h = project.tile_of_pc(GAIN, find);
    assert!(counts(&h, "7 rows"), "the table of this PC, not the project's");
    let put = |found| *there.lock().expect("no test panicked") = found;

    put(None);
    project.changed(&mut h);
    h.get_by_label_contains("This PC has nothing at data/gain");

    put(Some(Elsewhere::File(Arc::new(TextFile::new("Measured in the cold")))));
    project.changed(&mut h);
    h.run_steps(8);
    h.get_by_label_contains("Measured in the cold");

    put(Some(stored()));
    project.changed(&mut h);
    assert!(counts(&h, "7 rows"));
}

/// A project that the commands reach, with a finished table at [GAIN], and its tile.
fn reached() -> (Project, Harness<'static, EntryPanel>) {
    let tasks = Arc::new(SettledTasks::new());
    let commands = commands(tasks.clone());
    let project = Project { store: commands.captures().store().clone(), ..Project::new() };
    project.begin("gain", 5).finish().expect("whole");
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let api = (commands.caller().promises(runtime), manual);
    let h = project.tile_by(api, tasks, (GAIN, &Arc::new(Board::default().beside())), |panel| panel);
    (project, h)
}

/// Whether the control `label` cannot be used.
fn is_off(h: &Harness<'static, EntryPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// The table goes out through the one export window (FILE-15), as data or as a picture of its plot.
#[test]
fn a_table_is_exported_from_its_tile() {
    let (_project, mut h) = reached();
    h.get_by_label("Export…").click();
    h.run_steps(20);
    assert!(h.query_all_by_label_contains("could not be read").next().is_none());
    assert!(!is_off(&h, "Table") && !is_off(&h, "Picture"));
    assert!(is_off(&h, "Findings"), "no step made this table");
    h.get_by_label("Picture").click();
    h.run_steps(8);
    h.get_by_label("Light for paper");
}

/// "Export…" on the Data page opens the tile, which then opens the window once.
#[test]
fn the_page_has_the_tile_export_its_table() {
    let (project, mut h) = reached();
    export_entry(&h.ctx, project.store.project().id(), (at(COLD).path, None));
    h.run_steps(20);
    assert!(h.query_by_label("Findings").is_none(), "another table was asked for");
    export_entry(&h.ctx, project.store.project().id(), (at(GAIN).path, None));
    h.run_steps(20);
    h.get_by_label("Findings");
}

/// A table of this PC goes out as a picture alone: the commands reach the project's data.
#[test]
fn a_table_elsewhere_is_exported_as_a_picture_alone() {
    let (project, pc) = (Project::new(), Project::new());
    pc.begin_at("data/kept", "loss", 7).finish().expect("whole");
    let store = Arc::clone(&pc.store);
    let find: FindElsewhere =
        Arc::new(move |_: &DataRefOwned| Ok(Elsewhere::Stored { store: Arc::clone(&store), path: "data/kept".to_owned() }));
    let mut h = project.tile_of_pc("data/kept", find);
    h.get_by_label("Export…").click();
    h.run_steps(20);
    assert!(is_off(&h, "Table") && is_off(&h, "Findings") && !is_off(&h, "Picture"));
}

/// An entry of a module under the steps asks for the same view as the step itself, and one for other columns is not there.
#[test]
fn the_menu_of_a_table_offers_the_entries_of_modules_that_fit_its_columns() {
    let project = Project::new();
    project.begin("gain", 5).finish().expect("whole");
    let modules = made::with(vec![
        made::entry("smooth", vec![made::on_table(&[("gain", "dB")])], made::a_step()),
        made::entry("volts", vec![made::on_table(&[("gain", "V")])], made::a_step()),
        made::entry("later", vec![made::on_table(&[])], made::work("other_api", "x")),
    ]);
    let commands = commands(Arc::new(SettledTasks::new()));
    commands.use_modules(modules.clone());
    let menu = StepsMenu::new(move || modules.steps.clone()).with_entries(ModuleMenu::new({
        let commands = commands.clone();
        move || commands.module_entries()
    }));
    let board = Arc::new(Board::default().beside());
    let mut h = project.tile_as(GAIN, &board, |panel| panel.with_steps(menu));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Steps").click();
    h.run_steps(4);
    h.get_by_label(made::TITLE).click();
    h.run_steps(4);
    assert!(h.query_by_label("Do volts").is_none() && is_off(&h, "Do later"));
    h.get_by_label("Do smooth").click();
    h.run_steps(4);
    let Some(DataWish::StepOf(path, chosen)) = h.state_mut().take_wish() else {
        panic!("a step was chosen")
    };
    assert_eq!((path, chosen.module.as_str(), chosen.step), (at(GAIN).path, made::MODULE, made::step()));

    h.get_by_role_and_label(egui::accesskit::Role::Button, "Steps").click();
    h.run_steps(4);
    assert!(h.query_by_label(made::TITLE).is_some());
    commands.use_modules(made::without());
    h.run_steps(2);
    assert!(h.query_by_label(made::TITLE).is_none(), "turned off while the menu is open");
}

/// The steps of a program stand beside the app's own, each under the name of its module; a choice only asks for its view.
#[test]
fn the_menu_of_a_table_offers_the_steps_of_every_module_in_use() {
    let project = Project::new();
    project.begin("gain", 5).finish().expect("whole");
    let own = InUse::own().steps.remove(0);
    let mut program = own.clone();
    program.is_program = true;
    ("Lab filters".clone_into(&mut program.label), "org.example.filters".clone_into(&mut program.id));
    program.offers.truncate(1);
    "Even out".clone_into(&mut program.offers[0].label);
    let step = program.offers[0].id.clone();
    let modules = move || vec![own.clone(), program.clone()];
    let menu = StepsMenu::new(modules);
    let board = Arc::new(Board::default().beside());
    let mut h = project.tile_as(GAIN, &board, |panel| panel.with_steps(menu));
    let open = |h: &mut Harness<'static, EntryPanel>, choose: &str| {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Steps").click();
        h.run_steps(4);
        assert!(h.query_by_label("Lab filters").is_some() && h.query_by_label("a program").is_some());
        // the menu of two modules is longer than the window
        h.get_by_label(choose).click_accesskit();
        h.run_steps(4);
        h.state_mut().take_wish()
    };
    let Some(DataWish::StepOf(path, chosen)) = open(&mut h, "Even out") else {
        panic!("a step was chosen")
    };
    assert_eq!((path, chosen.module.as_str(), chosen.step), (at(GAIN).path, "org.example.filters", step));
    assert_eq!(open(&mut h, "Several steps, as a recipe"), Some(DataWish::Recipe(at(GAIN).path)));
    assert_eq!(h.state_mut().take_wish(), None, "asked once");
    assert!(is_off(&project.tile(GAIN), "Steps"), "off where nothing runs on it");
}
