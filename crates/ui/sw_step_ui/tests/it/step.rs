//! The view of a step (DATA-17), with runs that end only when a test ends them.

use crate::bench::table;
use core::ops::Range;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use egui::accesskit::Role as Widget;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_dataset::{
    Column, ColumnIndex, Columns, Conditions, DatasetError, HeldTable, Page, Role, RowCount, RowIndex, TableSource, TableState, Values,
};
use eventfull_module_api::SettingsGroupOwned;
use eventfull_step_api::{DrawnAs, DrawnOwned, StepModuleDyn};
use eventfull_step_module::api::{
    FigureOwned, FindingsOwned, InputInfoOwned, LimitOwned, OutputColumnOwned, OutputOwned, PlanOwned, Relation, RequestOwned, RoleNeeded,
    Rows, StepInfoOwned,
};
use eventfull_step_module::tables::{BandOwned, CellsOwned, ColumnAt, ColumnOwned, Measure, NoteLevel, NoteOwned, Place};
use eventfull_step_module::{Desk, Module, Result as StepResult, Step, Work, column, need, share, unfit};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use sw_data_ui::{OpenTable, Reader};
use sw_modules::{InUse, Listed, StartError, StartedBy, StepModule, Stopping};
use sw_session_host::{HeldTasks, Threads};
use sw_step_ui::{StepView, StepWish};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_si::Ppm;

const ACROSS: ColumnAt = ColumnAt { table: 0, column: 0 };
const VALUES: ColumnAt = ColumnAt { table: 0, column: 1 };

/// Where a run waits in its middle: it says that it is there, and goes on when it is told.
struct Gate {
    reached: Sender<()>,
    go: Mutex<Receiver<()>>,
}

/// What the made step does.
#[derive(Clone, Default)]
struct Plan {
    findings: FindingsOwned,
    /// The reason it refuses its column of values with.
    refusal: Option<&'static str>,
    /// Whether it gives no table.
    is_bare: bool,
    gate: Option<Arc<Gate>>,
    /// How many runs began.
    begun: Arc<AtomicUsize>,
}

/// Takes 2 away from each value and leaves 1 in the third row unexplained.
struct TakeTwo(Plan);

impl Step for TakeTwo {
    fn info(&self) -> StepInfoOwned {
        StepInfoOwned {
            id: "take-two".into(),
            label: "Take two away".into(),
            about: "Takes two away. It misleads where one is enough.".into(),
            menu: "Made".into(),
            settings: vec![],
            inputs: vec![InputInfoOwned {
                label: "Curve".into(),
                tables_min: 1,
                tables_max: 1,
                needs: vec![need("Axis", RoleNeeded::Independent), need("Values", RoleNeeded::Measured)],
            }],
            drawn: vec![],
        }
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        let values = column(request, VALUES)?.clone();
        if let Some(why) = self.0.refusal {
            return Err(unfit(Place::Column(VALUES), why));
        }
        if self.0.is_bare {
            return Ok(PlanOwned { tables: vec![], notes: vec![] });
        }
        let base = ColumnOwned { name: "base".into(), ..values.clone() };
        let made = |column, relation| OutputColumnOwned { column, relation };
        let table = OutputOwned {
            name: "Less two".into(),
            rows: Rows::Of { table: 0 },
            columns: vec![made(values, Relation::Replaces(VALUES)), made(base, Relation::TakenFrom(VALUES))],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, _: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        let plan = self.0.clone();
        Box::pin(async move {
            plan.begun.fetch_add(1, Ordering::SeqCst);
            let values = desk.numbers(1000).await?.remove(0).remove(1);
            // a run may settle long before the most rounds there can be
            desk.rest(Some(share(0.25))).await;
            if let Some(gate) = &plan.gate {
                gate.reached.send(()).expect("the test waits for it");
                gate.go.lock().expect("one run at a time").recv().expect("the test lets it go");
                desk.rest(Some(share(0.5))).await;
            }
            if !plan.is_bare {
                let result = values.iter().enumerate().map(|(row, value)| value - if row == 2 { 3.0 } else { 2.0 });
                let cells = vec![CellsOwned::numbers(result.collect()), CellsOwned::numbers(vec![2.0; values.len()])];
                desk.give(0, cells).await;
            }
            Ok(plan.findings)
        })
    }
}

fn module(plan: Plan) -> StepModule {
    let make = move || Module::new("org.example.steps", "Made steps", "1.0.0", "MIT").step(TakeTwo(plan.clone()));
    let module = make();
    let shape = module.shape().expect("it describes itself");
    let offers = module.steps().steps;
    Listed::own(shape, offers, move || -> Box<dyn StepModuleDyn> { Box::new(make()) })
}

/// The made step with two regions to draw, each in a group of its own.
fn two_drawn() -> StepModule {
    let mut module = module(Plan::default());
    let own = InUse::own().steps.remove(0);
    let group = own.groups.iter().find(|group| group.id.ends_with(".cut")).expect("the app cuts a region");
    for id in ["org.example.steps.first", "org.example.steps.second"] {
        module.groups.push(SettingsGroupOwned { id: id.into(), ..group.clone() });
        module.offers[0].settings.push(id.into());
        module.offers[0].drawn.push(DrawnOwned {
            group: id.into(),
            field: "kept".into(),
            shape: DrawnAs::Regions,
            items_max: 4,
            input: 0,
            across: 0,
        });
    }
    module
}

fn curve() -> OpenTable {
    table("curve", held_curve())
}

/// The first rows of [held_curve], as many as `rows` says: more may come.
struct Growing {
    held: HeldTable,
    rows: Arc<AtomicU64>,
}

impl TableSource for Growing {
    fn columns(&self) -> &Columns {
        self.held.columns()
    }

    fn conditions(&self) -> &Conditions {
        self.held.conditions()
    }

    fn row_count(&self) -> RowCount {
        RowCount::new(self.rows.load(Ordering::SeqCst))
    }

    fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
        let end = RowIndex::new(rows.end.get().min(self.row_count().get()));
        self.held.rows(columns, rows.start..end)
    }

    fn state(&self) -> TableState {
        TableState::Growing
    }
}

/// 40 rows of a band on a slope, and a second column of values.
fn held_curve() -> HeldTable {
    let shift = Column::number("shift", "1/cm").role(Role::Independent);
    let columns = Columns::new(vec![shift, Column::number("counts", ""), Column::number("other", "")]).expect("three columns");
    let places: Vec<f64> = (0..40).map(f64::from).collect();
    let counts: Vec<f64> = places.iter().map(|at| 50.0 + at + 80.0 / (1.0 + (at - 20.0).powi(2))).collect();
    let other = counts.iter().map(|count| count / 2.0).collect();
    let cells = vec![Values::Numbers(places), Values::Numbers(counts), Values::Numbers(other)];
    HeldTable::new(columns, Conditions::default(), cells).expect("cells that fit")
}

/// A view and what it asked of its caller.
struct Tile {
    view: StepView,
    reader: Reader,
    wishes: Vec<StepWish>,
}

struct Window {
    h: Harness<'static, Tile>,
    held: Arc<HeldTasks>,
}

impl Window {
    /// A window whose runs and reads wait for [Self::end].
    fn new(module: StepModule, step: usize) -> Self {
        Self::over(curve(), module, step)
    }

    fn over(table: OpenTable, module: StepModule, step: usize) -> Self {
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let held = Arc::new(HeldTasks::new("sw-data-read", Arc::new(Threads)));
        let reader = Reader::new(runtime, held.clone());
        let view = StepView::new(vec![table], module, step).expect("the module has the step");
        let tile = Tile { view, reader, wishes: Vec::new() };
        let ui = |tile: &mut Tile, ui: &mut egui::Ui| tile.wishes.extend(tile.view.ui(ui, &tile.reader));
        let mut h = sw_ui_testkit::settled(vec2(1200.0, 1000.0), manual, ui, tile);
        h.run_steps(4);
        Self { h, held }
    }

    /// The app's own baseline.
    fn baseline() -> Self {
        let module = InUse::own().steps.remove(0);
        let step = module.offers.iter().position(|step| step.id == "baseline").expect("the app has a baseline");
        Self::new(module, step)
    }

    /// Writes `text` over the asymmetry, the first text field of the baseline.
    fn write_asymmetry(&mut self, text: &str) {
        self.h.get_all_by_role(Widget::TextInput).next().expect("the asymmetry").focus();
        self.h.run_steps(2);
        self.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        self.h.run_steps(2);
        self.h.get_all_by_role(Widget::TextInput).next().expect("the asymmetry").type_text(text);
        self.h.run_steps(4);
    }

    fn of(plan: Plan) -> Self {
        Self::new(module(plan), 0)
    }

    /// Ends every run and read, and those that follow them.
    fn end(&mut self) {
        while let Some(work) = self.held.take() {
            futures_lite::future::block_on(work);
            self.h.run_steps(4);
        }
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(4);
    }

    fn has(&self, part: &str) -> bool {
        self.h.query_all_by_label_contains(part).next().is_some()
    }

    /// Takes `column` for the need of values.
    fn take_values(&mut self, now: &str, column: &str) {
        self.click(&format!("Values: {now}"));
        self.click(column);
    }
}

const OLDER: &str = "The result in view is older";

#[test]
fn input_what_is_taken_away_result_and_rest_are_in_the_plot_each_to_hide() {
    let mut window = Window::of(Plan::default());
    window.h.get_by_label("Axis: shift (1/cm)");
    window.h.get_by_label("Values: counts");
    window.end();
    window.h.get_by_label("Done.");
    for curve in ["counts", "Result: counts", "Taken away: base", "Rest: counts"] {
        window.h.get_by_label(&format!("Show {curve}"));
        window.h.get_by_label(curve);
    }
    window.h.get_by_label("Plot of curve");
    window.click("Show Taken away: base");
    window.end();
    assert!(window.h.query_by_label("Taken away: base").is_none(), "the legend no longer has it");
    window.click("Show Taken away: base");
    window.end();
    window.h.get_by_label("Taken away: base");
}

#[test]
fn a_run_that_ends_early_does_not_look_unfinished() {
    let mut window = Window::of(Plan::default());
    window.h.get_by_label("Progress of the run");
    window.end();
    window.h.get_by_label("Done.");
    assert!(window.h.query_by_label("Progress of the run").is_none());
    assert!(!window.has("% of the most"));
}

#[test]
fn the_newest_choice_takes_the_place_of_the_run_that_goes() {
    let plan = Plan::default();
    let begun = Arc::clone(&plan.begun);
    let mut window = Window::of(plan);
    window.take_values("counts", "other");
    window.end();
    assert_eq!(begun.load(Ordering::SeqCst), 1, "the first run was stopped before it began");
    window.h.get_by_label("Done.");
    window.h.get_by_label("Show Result: other");
}

#[test]
fn the_last_result_stays_marked_as_older_until_the_next_is_there() {
    let mut window = Window::of(Plan::default());
    window.end();
    assert!(!window.has(OLDER));
    window.take_values("counts", "other");
    assert!(window.has(OLDER));
    window.h.get_by_label("Show Result: counts");
    window.click("Keep");
    assert!(window.h.state().wishes.is_empty(), "an older result can not be kept");
    window.end();
    assert!(!window.has(OLDER));
    window.h.get_by_label("Show Result: other");
}

#[test]
fn a_long_run_says_how_far_it_is_and_can_be_stopped() {
    let (reached, is_there) = channel();
    let (go, going) = channel();
    let gate = Arc::new(Gate { reached, go: Mutex::new(going) });
    let mut window = Window::of(Plan { gate: Some(gate), ..Plan::default() });
    let mut threads = Vec::new();
    while let Some(work) = window.held.take() {
        threads.push(std::thread::spawn(move || futures_lite::future::block_on(work)));
    }
    is_there.recv().expect("the run gets to its middle");
    window.h.run_steps(2);
    window.h.get_by_label("Working: 25 % of the most it can take.");
    window.click("Stop");
    go.send(()).expect("the run waits");
    for thread in threads {
        thread.join().expect("the work ends");
    }
    window.h.run_steps(4);
    window.h.get_by_label("Stopped.");
    window.h.get_by_label("Show counts");
    assert!(!window.has("Show Result"), "it made nothing");

    // the second run passes the gate at once
    go.send(()).expect("the gate is there");
    window.click("Run again");
    window.end();
    window.h.get_by_label("Done.");
}

#[test]
fn new_rows_do_not_undo_a_stop() {
    let rows = Arc::new(AtomicU64::new(30));
    let source = Growing { held: held_curve(), rows: Arc::clone(&rows) };
    let plan = Plan::default();
    let begun = Arc::clone(&plan.begun);
    let mut window = Window::over(table("curve", source), module(plan), 0);
    window.click("Stop");
    window.end();
    window.h.get_by_label("Stopped.");
    rows.store(40, Ordering::SeqCst);
    window.h.run_steps(4);
    window.end();
    window.h.get_by_label("Stopped.");
    assert_eq!(begun.load(Ordering::SeqCst), 0, "no run began by itself");
    window.click("Run again");
    window.end();
    window.h.get_by_label("Done.");
}

#[test]
fn a_program_starts_for_the_person_and_hears_a_stop() {
    let (reached, is_there) = channel();
    let (go, going) = channel::<()>();
    let gate = Gate { reached, go: Mutex::new(going) };
    let told = Arc::new(Mutex::new(Vec::new()));
    let tells = Arc::clone(&told);
    let make = || Module::new("org.example.steps", "Made steps", "1.0.0", "MIT").step(TakeTwo(Plan::default()));
    let start = move |by: StartedBy, stopping: Stopping| -> Result<Box<dyn StepModuleDyn>, StartError> {
        gate.reached.send(()).expect("the test waits for it");
        gate.go.lock().expect("one start at a time").recv().expect("the test lets it go");
        tells.lock().expect("one start at a time").push((by, stopping()));
        if stopping() {
            Err("it was stopped".into())
        } else {
            Ok(Box::new(make()))
        }
    };
    let module = Listed::program_for(make().shape().expect("it describes itself"), make().steps().steps, start);
    let mut window = Window::new(module, 0);
    let mut threads = Vec::new();
    while let Some(work) = window.held.take() {
        threads.push(std::thread::spawn(move || futures_lite::future::block_on(work)));
    }
    is_there.recv().expect("the program starts");
    window.click("Stop");
    go.send(()).expect("the start waits");
    for thread in threads {
        thread.join().expect("the work ends");
    }
    window.h.run_steps(4);
    window.h.get_by_label("Stopped.");
    assert_eq!(*told.lock().expect("the start ended"), [(StartedBy::Person, true)]);
}

#[test]
fn a_refusal_stands_at_its_column_and_the_plot_stays() {
    let mut window = Window::of(Plan { refusal: Some("The values fall."), ..Plan::default() });
    window.end();
    let told = window.h.get_by_label("The values fall.").rect();
    let column = window.h.get_by_label("Values: counts").rect();
    assert!(told.top() >= column.bottom(), "it stands under the column");
    assert!(told.top() - column.bottom() < column.height(), "and next to it");
    window.h.get_by_label("The step made nothing of what is set.");
    window.h.get_by_label("Plot of curve");
}

#[test]
fn a_refused_setting_keeps_the_last_result() {
    let mut window = Window::baseline();
    window.end();
    window.h.get_by_label("Done.");
    window.write_asymmetry("0");
    window.end();
    window.h.get_by_label("The step made nothing of what is set.");
    assert!(window.has(OLDER));
    window.h.get_by_label("Show Result: counts");
}

#[test]
fn the_app_s_own_baseline_follows_its_setting() {
    let mut window = Window::baseline();
    window.end();
    window.h.get_by_label("Show Taken away: counts baseline");
    assert!(window.has("0 drawn"), "the regions left out have a row of their own");
    window.write_asymmetry("0.02");
    assert!(window.has(OLDER));
    window.end();
    window.h.get_by_label("Done.");
}

#[test]
fn a_region_drawn_in_the_plot_is_a_setting_of_the_next_run() {
    let mut window = Window::baseline();
    window.end();
    window.click("Add region");
    assert!(window.has("1 drawn"), "the settings have what the plot gave");
    assert!(window.has(OLDER), "and it is another run");
    window.end();
    window.h.get_by_label("Done.");
    assert!(!window.has(OLDER));
}

#[test]
fn the_undo_of_one_drawn_setting_is_not_that_of_another() {
    let mut window = Window::new(two_drawn(), 0);
    window.end();
    window.click("Add region");
    window.h.get_by_label_contains("Regions: 1 of ").click();
    window.h.run_steps(4);
    window.click("Remove all");
    window.end();
    let is_off = |window: &Window| window.h.get_by_label("Undo drawing").accesskit_node().is_disabled();
    assert!(!is_off(&window), "what was drawn for the first can come back");
    window.h.get_all_by_label("Kept").nth(1).expect("the second setting").click();
    window.h.run_steps(4);
    assert!(is_off(&window), "nothing was drawn for the second");
    window.click("Undo drawing");
    assert!(!window.has("1 drawn"), "and nothing comes into it");
}

fn doubtful() -> NoteOwned {
    NoteOwned {
        level: NoteLevel::Doubtful,
        place: Place::All,
        text: "It did not settle in 50 rounds.".into(),
    }
}

#[test]
fn a_run_that_did_not_settle_or_found_nothing_says_so() {
    let findings = FindingsOwned { notes: vec![doubtful()], ..FindingsOwned::default() };
    let mut window = Window::of(Plan { findings, is_bare: true, ..Plan::default() });
    window.end();
    window.h.get_by_label("Doubtful: It did not settle in 50 rounds.");
    window.h.get_by_label("The step found nothing.");
    window.click("Keep");
    assert!(window.h.state().wishes.is_empty(), "there is nothing to keep");
}

#[test]
fn figures_and_bands_have_their_errors() {
    let number = |value, error| Measure { value, error };
    let findings = FindingsOwned {
        bands: vec![BandOwned {
            across: ACROSS,
            of: VALUES,
            name: "G".into(),
            place: number(20.0468, Some(0.0314)),
            width: number(2.0, None),
            height: number(80.0, Some(4.0)),
            area: number(250.0, Some(12.0)),
        }],
        figures: vec![FigureOwned {
            name: "Area D/G".into(),
            unit: String::new(),
            place: Place::All,
            number: number(1.23456, Some(0.0451)),
        }],
        ..FindingsOwned::default()
    };
    let mut window = Window::of(Plan { findings, ..Plan::default() });
    window.end();
    window.h.get_by_label("Area D/G: 1.23 ± 0.05");
    window.h.get_by_label("G: at 20.05 ± 0.03 1/cm, width 2 1/cm, height 80 ± 4, area 250 ± 12 1/cm");
    window.h.get_by_label("Show Bands: counts");
}

#[test]
fn what_did_not_show_has_its_limit_and_counts_as_a_result() {
    let findings = FindingsOwned {
        limits: vec![LimitOwned {
            name: "Height at 1590 1/cm".into(),
            unit: "Cnt".into(),
            place: Place::All,
            at_most: 244.0,
            confidence: Ppm::new(950_000),
        }],
        ..FindingsOwned::default()
    };
    let mut window = Window::of(Plan { findings, is_bare: true, ..Plan::default() });
    window.end();
    window.h.get_by_label("Height at 1590 1/cm: at most 244 Cnt (95 %)");
    assert!(window.h.query_by_label("The step found nothing.").is_none());
}

#[test]
fn the_caller_is_asked_to_keep_and_to_close() {
    let mut window = Window::of(Plan::default());
    window.click("Keep");
    assert!(window.h.state().wishes.is_empty(), "nothing is made yet");
    window.end();
    window.click("Keep");
    window.click("Close");
    let wishes = &window.h.state().wishes;
    let [StepWish::Keep(made), StepWish::Close] = wishes.as_slice() else {
        panic!("one to keep, then one to close: {wishes:?}");
    };
    assert_eq!((made.by.module.as_str(), made.by.entry.as_str()), ("org.example.steps", "take-two"));
    assert_eq!(made.inputs[0].table, curve().at, "it says which table it read");
    assert_eq!(made.inputs[0].columns, [("shift".to_owned(), 0), ("counts".to_owned(), 1)]);
    assert_eq!(made.made.tables[0].name, "Less two");
    assert_eq!(made.settings, "", "nothing was set");
}

#[test]
fn a_step_the_module_does_not_have_has_no_view() {
    assert!(StepView::new(vec![curve()], module(Plan::default()), 1).is_none());
    assert!(StepView::new(Vec::new(), module(Plan::default()), 0).is_none(), "nor has one without a table");
}

#[test]
fn a_step_beside_its_plot_looks_as_kept() {
    let mut window = Window::baseline();
    window.end();
    window.h.snapshot_options("data_step", &sw_ui_testkit::snapshot_options());
}
