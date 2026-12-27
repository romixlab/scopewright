//! A step on an entry of the project in a tile (DATA-17): chosen by the person, its result kept as a recipe's.

use crate::bench::{PAGE, commands};
use crate::entry::record;
use crate::tiles::at;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_core::{Actor, ActorId};
use eventfull_dataset::{Column, Columns, Conditions, NewTable, OpenDataset, Role, TableSource as _, TableWriter, Values};
use eventfull_store::Store;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_commands::{Commands, SettledTasks};
use sw_data_ui::{InFront, Reader, StepName, StepPanel};
use sw_modules::{InUse, StepModule};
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
    let shift = Column::number("shift", "1/cm").role(Role::Independent);
    let columns = Columns::new(vec![shift, Column::number("counts", "")]).expect("two columns");
    let new = NewTable {
        path: CURVE.to_owned(),
        replace: true,
        columns,
        conditions: Conditions::default(),
        note: String::new(),
        by: Actor { id: ActorId(1), session: 0 },
        record: record(),
    };
    let places: Vec<f64> = (0..rows).map(f64::from).collect();
    let counts = places.iter().map(|at| 50.0 + at + 80.0 / (1.0 + (at - 20.0).powi(2))).collect();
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
        let tasks = Arc::new(SettledTasks::new());
        let commands = commands(tasks.clone());
        put_curve(commands.captures().store(), 40);
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let reader = Reader::new(runtime.clone(), tasks.clone());
        let (moves, stores) = (Arc::new(AtomicU64::new(0)), commands.clone());
        let moved = Arc::clone(&moves);
        let in_front = InFront {
            store: Box::new(move || Arc::clone(stores.captures().store())),
            moves: Box::new(move || moved.load(Ordering::Relaxed)),
        };
        let modules = move || vec![module.clone()];
        let panel = made(StepPanel::new(commands.caller().promises(runtime), reader, in_front, modules, at(CURVE).path));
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
