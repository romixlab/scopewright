//! A step on tables of the project in a tile (DATA-17): chosen by the person, its result kept as a recipe's.

use crate::bench::{PAGE, at, commands, record};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_core::{Actor, ActorId};
use eventfull_dataset::{Column, Columns, Conditions, NewTable, OpenDataset, Role, TableSource as _, TableWriter, Values};
use eventfull_store::Store;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_commands::{Commands, SettledTasks};
use sw_data_ui::{InFront, Reader, StepName};
use sw_modules::{InUse, StepModule};
use sw_step_ui::{StepPanel, StepWidget};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

pub(crate) const CURVE: &str = "data/curve";
const RESULT: &str = "data/curve baseline";
/// Frames that all the reads, runs and calls of a click end within.
pub(crate) const FRAMES: usize = 40;

struct Window {
    h: Harness<'static, StepPanel>,
    commands: Commands,
    moves: Arc<AtomicU64>,
}

/// A band on a slope of `rows` rows at [CURVE], in the place of what lies there.
pub(crate) fn put_curve(store: &Arc<Store>, rows: u32) {
    put_scan(store, CURVE, ("1/cm", rows));
}

/// The same band at `path`, its axis in `unit`, in the place of what lies there. Where the path ends in a digit, it has a noise
/// that the digit chooses, as repeated scans do.
pub(crate) fn put_scan(store: &Arc<Store>, path: &str, (unit, rows): (&str, u32)) {
    let shift = Column::number("shift", unit).role(Role::Independent);
    let columns = Columns::new(vec![shift, Column::number("counts", "")]).expect("two columns");
    let new = NewTable {
        path: path.to_owned(),
        replace: true,
        columns,
        conditions: Conditions::default(),
        note: String::new(),
        by: Actor { id: ActorId(1), session: 0 },
        record: record(),
    };
    let places: Vec<f64> = (0..rows).map(f64::from).collect();
    let scan = path.chars().next_back().and_then(|last| last.to_digit(10));
    let noise = |at: usize| scan.map_or(0.0, |scan| [0.3, -0.2, 0.1, -0.4, 0.2, 0.0, -0.1][(at * scan as usize) % 7]);
    let band = |at: &f64| 50.0 + at + 80.0 / (1.0 + (at - 20.0).powi(2));
    let counts = places.iter().enumerate().map(|(row, at)| band(at) + noise(row)).collect();
    let mut writer = TableWriter::create(store, new).expect("made");
    writer.append(vec![Values::Numbers(places), Values::Numbers(counts)]).expect("rows");
    writer.finish().expect("whole");
}

/// The app's own steps.
pub(crate) fn own() -> StepModule {
    InUse::own().steps.remove(0)
}

impl Window {
    /// The tile over [CURVE] of a new project, with the steps of `module`.
    fn new(module: StepModule) -> Self {
        Self::made(module, |panel| panel)
    }

    /// [Self::new], its tile as `made` makes it.
    fn made(module: StepModule, made: impl FnOnce(StepPanel) -> StepPanel) -> Self {
        Self::on(module, &[(CURVE, "1/cm")], made)
    }

    /// The tile over a table at each of `paths`, its axis in the unit beside it.
    fn on(module: StepModule, paths: &[(&str, &str)], made: impl FnOnce(StepPanel) -> StepPanel) -> Self {
        Self::among(module, (paths, &[]), made)
    }

    /// The tile over a table at each of `paths`, in a project that has `others` too.
    fn among(module: StepModule, (paths, others): (&[(&str, &str)], &[(&str, &str)]), made: impl FnOnce(StepPanel) -> StepPanel) -> Self {
        let tasks = Arc::new(SettledTasks::new());
        let commands = commands(tasks.clone());
        for (path, unit) in paths.iter().chain(others) {
            put_scan(commands.captures().store(), path, (unit, 40));
        }
        let paths = paths.iter().map(|(path, _)| at(path).path).collect();
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let reader = Reader::new(runtime.clone(), tasks.clone());
        let (moves, stores) = (Arc::new(AtomicU64::new(0)), commands.clone());
        let moved = Arc::clone(&moves);
        let in_front = InFront {
            store: Box::new(move || Arc::clone(stores.captures().store())),
            moves: Box::new(move || moved.load(Ordering::Relaxed)),
        };
        let modules = move || vec![module.clone()];
        let panel = made(StepPanel::new(commands.caller().promises(runtime), reader, in_front, modules, paths));
        let mut h = sw_ui_testkit::settled_with(PAGE, (manual, tasks), |panel: &mut StepPanel, ui| panel.ui(ui), panel);
        ve_theme::setup(&h.ctx);
        h.run_steps(FRAMES);
        Self { h, commands, moves }
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(FRAMES);
    }

    fn has(&self, part: &str) -> bool {
        self.h.query_all_by_label_contains(part).next().is_some()
    }

    fn store(&self) -> Arc<Store> {
        Arc::clone(self.commands.captures().store())
    }
}

#[test]
fn a_result_is_kept_beside_the_table_and_says_how_it_was_made() {
    let mut window = Window::new(own());
    window.click("Take the baseline away");
    window.h.get_by_label("Done.");
    window.click("Keep");
    assert!(window.has("Kept as data/curve baseline."));
    assert_eq!(window.h.state_mut().take_kept(), Some(at(RESULT).path));
    let store = window.store();
    let OpenDataset::Table(result) = eventfull_dataset::open(&store, RESULT).expect("it opens") else {
        panic!("a table")
    };
    assert_eq!(result.row_count().get(), 40);
    let made = store.run_record(store.path_value(RESULT).expect("there").runs[0]).expect("a record");
    assert!(made.application.is_some_and(|by| by.ty.path.contains("RecipeResult")), "it knows its recipe");

    window.click("Keep");
    assert!(window.has("The result was not kept"), "its name is in use");
    assert!(window.has("Tick \"Replace\""), "the box the person sees");
    window.click("Replace");
    window.click("Keep");
    assert!(window.has("Kept as data/curve baseline."));

    window.click("Close");
    window.click("Take the baseline away");
    window.click("Keep");
    assert!(window.has("Kept as data/curve baseline 2."), "the next one gets a free name");
}

#[test]
fn a_program_with_the_network_gets_no_other_table_than_the_one_it_was_chosen_for() {
    for (has_network, goes_on) in [(false, true), (true, false)] {
        let mut window = Window::new(own().with_network(has_network));
        assert_eq!(window.has("has the network"), has_network);
        window.click("Take the baseline away");
        window.h.get_by_label("Done.");
        put_curve(&window.store(), 50);
        window.moves.fetch_add(1, Ordering::Relaxed);
        window.h.run_steps(FRAMES);
        assert_eq!(window.has("Done."), goes_on, "with the network: {has_network}");
    }
}

/// The step chosen in the menu of a table: its view opens at once, and one that went meanwhile leaves the list with a word.
#[test]
fn a_step_chosen_before_opens_and_one_that_is_gone_says_so() {
    let name = |step: &str| StepName { module: own().id, step: step.to_owned() };
    let mut window = Window::made(own(), |panel| panel.with_step(name("baseline")));
    window.h.get_by_label("Done.");
    window.click("Close");
    assert!(!window.has("Done."), "back in the list");
    let gone = Window::made(own(), |panel| panel.with_step(name("no-such-step")));
    assert!(gone.has("not in use any more"));
    assert!(gone.has("Take the baseline away"), "the others are offered");
}

const COMBINE: &str = "Combine repeated scans";
/// Three scans along one axis.
const SCANS: [(&str, &str); 3] = [("data/scan 1", "1/cm"), ("data/scan 2", "1/cm"), ("data/scan 3", "1/cm")];

/// The names of the tables that `path` was made of.
fn inputs_of(store: &Arc<Store>, path: &str) -> Vec<String> {
    let run = store.path_value(path).expect("it is there").runs[0];
    let record = store.run_record(run).expect("a record");
    record.inputs.iter().map(|input| format!("{input:?}")).collect()
}

#[test]
fn three_tables_are_combined_and_the_result_names_each() {
    let mut window = Window::on(own(), &SCANS, |panel| panel);
    window.click(COMBINE);
    window.h.get_by_label("Done.");
    for name in ["scan 1", "scan 2", "scan 3"] {
        window.h.get_by_label(&format!("Take {name} out of Scans"));
    }
    window.click("Keep");
    assert!(window.has("Kept as data/scan 1 combine."));
    let store = window.store();
    let OpenDataset::Table(result) = eventfull_dataset::open(&store, "data/scan 1 combine").expect("it opens") else {
        panic!("a table")
    };
    assert_eq!(result.row_count().get(), 40);
    let read = inputs_of(&store, "data/scan 1 combine");
    assert_eq!(read.len(), 3, "each table is named: {read:?}");
}

/// A step of one table stays in the list of several, off with the reason.
#[test]
fn a_step_that_takes_fewer_tables_is_off() {
    let window = Window::on(own(), &SCANS, |panel| panel);
    assert!(window.h.get_by_label("Take the baseline away").accesskit_node().is_disabled());
    assert!(!window.h.get_by_label(COMBINE).accesskit_node().is_disabled());
}

#[test]
fn a_table_is_added_from_the_project_and_taken_out() {
    let mut window = Window::among(own(), (&SCANS[..2], &[("data/late", "1/cm")]), |panel| panel);
    window.click(COMBINE);
    assert!(!window.has("Done."), "two are too few");
    window.h.get_by_label_contains("Add a table to Scans").click();
    window.h.run_steps(FRAMES);
    window.click("data/late");
    window.h.get_by_label("Done.");
    let paths: Vec<_> = window.h.state().paths().cloned().collect();
    assert_eq!(paths, [SCANS[0].0, SCANS[1].0, "data/late"].map(|path| at(path).path));

    window.click("Take scan 2 out of Scans");
    assert!(!window.has("Done."), "two are left");
    let paths: Vec<_> = window.h.state().paths().cloned().collect();
    assert_eq!(paths, [SCANS[0].0, "data/late"].map(|path| at(path).path), "the layout keeps those that are left");
}

/// The result is named after the first table, also once the one that was first is out.
#[test]
fn the_name_of_a_result_follows_the_first_table() {
    let paths = [SCANS[0], SCANS[1], SCANS[2], ("data/late", "1/cm")];
    let mut window = Window::on(own(), &paths, |panel| panel);
    window.click(COMBINE);
    let name = |window: &Window| window.h.get_by_label("Keep as").value().unwrap_or_default();
    assert_eq!(name(&window), "scan 1 combine");
    window.click("Take scan 1 out of Scans");
    assert_eq!(name(&window), "scan 2 combine");
}

/// One along another axis is named with the reason; the others stay in the plot and in the list.
#[test]
fn a_table_that_does_not_fit_is_named_beside_the_others() {
    let paths = [SCANS[0], ("data/odd", "s"), SCANS[1], SCANS[2]];
    let mut window = Window::on(own(), &paths, |panel| panel);
    window.click(COMBINE);
    assert!(window.has("odd: It is not in the plot: its axis is in \"s\""));
    window.h.get_by_label("Take scan 1 out of Scans");
    window.click("Take odd out of Scans");
    window.h.get_by_label("Done.");
    assert!(!window.has("odd: "), "nothing is off any more");
}

#[test]
fn a_program_with_the_network_closes_when_one_of_its_tables_changes() {
    let mut window = Window::on(own().with_network(true), &SCANS, |panel| panel);
    window.click(COMBINE);
    window.h.get_by_label("Done.");
    put_scan(&window.store(), SCANS[1].0, ("1/cm", 50));
    window.moves.fetch_add(1, Ordering::Relaxed);
    window.h.run_steps(FRAMES);
    assert!(!window.has("Done."), "the new table was not chosen for it");
    window.h.get_by_label(COMBINE);
}

#[test]
fn a_layout_of_one_table_still_opens_and_one_of_several_keeps_them() {
    let old = r#"{ "path": "data/curve" }"#;
    let old: StepWidget = serde_json::from_str(old).expect("the form of an older version");
    assert_eq!(serde_json::to_value(&old).expect("it is saved")["path"], "data/curve");
    let several = StepWidget::of(&SCANS.map(|(path, _)| at(path).path));
    let saved = serde_json::to_value(&several).expect("it is saved");
    assert_eq!(saved["path"], "data/scan 1");
    assert_eq!(saved["more"], serde_json::json!(["data/scan 2", "data/scan 3"]));
    assert!(!saved.to_string().contains("combine"), "never the step");
}

/// Beside the Data page the tile has half a window: the names of its curves wrap there, and nothing widens the tile.
#[test]
fn the_tile_of_half_a_window_holds_its_plot_and_its_controls() {
    const WIDE: f32 = 520.0;
    for (paths, step) in [(&SCANS[..], COMBINE), (&SCANS[..1], "Fit bands")] {
        let mut window = Window::on(own(), paths, |panel| panel);
        window.h.set_size(egui::vec2(WIDE, 900.0));
        window.click(step);
        window.h.run_steps(FRAMES);
        for node in window
            .h
            .query_all(egui_kittest::kittest::By::new().predicate(|node| node.label().is_some() || node.value().is_some()))
        {
            let rect = node.rect();
            let what = node.accesskit_node().label().or_else(|| node.accesskit_node().value());
            assert!(rect.right() <= WIDE, "{step}: {what:?} lies at {rect:?}");
        }
    }
}
