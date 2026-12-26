//! An entry of a project in a tile: opened from its store, followed as it grows, is replaced and goes.

use crate::bench::{PAGE, api};
use crate::tiles::at;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_core::{Actor, ActorId, PathEditOwned, ProducerOwned, RemovePathOwned, RunRecordOwned};
use eventfull_dataset::{
    Axis, CellBox, Column, Columns, Conditions, NewGrid, NewTable, Parts, Quantity, TableWriter, Unit, Values, write_grid,
};
use eventfull_store::{Store, StoreOptions};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_commands::SettledTasks;
use sw_data::files::FileWriter;
use sw_data_ui::{EntryPanel, InFront, Reader};
use ww_version::{FullVersionOwned, VersionOwned};

const GAIN: &str = "data/gain";

/// A project, and how often a window was told that another one is in front.
struct Project {
    store: Arc<Store>,
    moves: Arc<AtomicU64>,
    _root: tempfile::TempDir,
}

fn by() -> Actor {
    Actor { id: ActorId(1), session: 0 }
}

fn record() -> RunRecordOwned {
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
    fn new() -> Self {
        let root = tempfile::tempdir().expect("scratch");
        let store = Store::open(&root.path().join("p.wwt"), StoreOptions::deterministic()).expect("a project");
        Self { store: Arc::new(store), moves: Arc::default(), _root: root }
    }

    /// A table of a level and a column named `second`, being written, with `count` rows.
    fn begin(&self, second: &str, count: u32) -> TableWriter {
        let columns = Columns::new(vec![Column::number("level", "V"), Column::number(second, "dB")]).expect("two columns");
        let new = NewTable {
            path: GAIN.to_owned(),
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
        let (api, manual) = api();
        let tasks = Arc::new(SettledTasks::new());
        let reader = Reader::new(api.runtime().clone(), tasks.clone());
        let (store, moves) = (Arc::clone(&self.store), Arc::clone(&self.moves));
        let in_front = InFront {
            store: Box::new(move || Arc::clone(&store)),
            moves: Box::new(move || moves.load(Ordering::Relaxed)),
        };
        let panel = EntryPanel::new(api, reader, in_front, at(path).path);
        let mut h = sw_ui_testkit::settled_with(PAGE, (manual, tasks), |panel: &mut EntryPanel, ui| panel.ui(ui), panel);
        ve_theme::setup(&h.ctx);
        h.run_steps(8);
        h
    }

    /// Has the tile `h` look again.
    fn changed(&self, h: &mut Harness<'static, EntryPanel>) {
        self.moves.fetch_add(1, Ordering::Relaxed);
        h.run_steps(8);
    }

    fn remove(&self) {
        let gone = PathEditOwned::Remove(RemovePathOwned { path: GAIN.to_owned() });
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
    h.get_by_label("Fold the rows");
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
        file.finish(by()).expect("kept");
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
