//! The panel of a recipe (DATA-20): its steps added, moved, switched and run, and one whose module is gone.

use crate::bench::{PAGE, at, commands};
use crate::step_tile::{CURVE, FRAMES, own, put_curve, put_scan};
use egui::{Event, Modifiers, PointerButton, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_dataset::{OpenDataset, TableSource as _};
use std::sync::{Arc, Mutex};
use sw_commands::{Commands, SettledTasks};
use sw_data_ui::{InFront, Reader};
use sw_modules::StepModule;
use sw_recipe_ui::RecipePanel;
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

pub(crate) const RESULT: &str = "data/curve result";
pub(crate) const RECIPE: &str = "data/curve steps";
const SPIKES: &str = "Take spikes away";
pub(crate) const BASELINE: &str = "Take the baseline away";

/// Room for a step with its plot, and for all that stands below it.
pub(crate) const TALL: egui::Vec2 = vec2(1050.0, 1100.0);

pub(crate) struct Window {
    pub(crate) h: Harness<'static, RecipePanel>,
    pub(crate) commands: Commands,
    /// What the work of the session runs on.
    pub(crate) tasks: Arc<SettledTasks>,
    modules: Arc<Mutex<Vec<StepModule>>>,
}

/// The panel of `path` in the project of `commands`, as its tile makes it.
pub(crate) fn panel_of(
    (commands, tasks): (&Commands, &Arc<SettledTasks>),
    runtime: Runtime,
    modules: impl Fn() -> Vec<StepModule> + Send + 'static,
    path: &str,
) -> RecipePanel {
    let reader = Reader::new(runtime.clone(), tasks.clone());
    let stores = commands.clone();
    let in_front = InFront {
        store: Box::new(move || Arc::clone(stores.captures().store())),
        moves: Box::new(|| 0),
    };
    sw_step_ui::recipe_panel(commands.caller().promises(runtime), reader, in_front, modules, at(path).path)
}

impl Window {
    /// The panel of `path` in the project of `commands`, with the steps of `modules`.
    fn on(commands: Commands, tasks: Arc<SettledTasks>, path: &str, modules: Vec<StepModule>) -> Self {
        Self::sized(PAGE, (commands, tasks), path, modules)
    }

    /// [Self::on] in a window of `size`.
    fn sized(size: egui::Vec2, (commands, tasks): (Commands, Arc<SettledTasks>), path: &str, modules: Vec<StepModule>) -> Self {
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let modules = Arc::new(Mutex::new(modules));
        let in_use = Arc::clone(&modules);
        let in_use = move || in_use.lock().expect("one at a time").clone();
        let panel = panel_of((&commands, &tasks), runtime, in_use, path);
        let mut h = sw_ui_testkit::settled_with(size, (manual, Arc::clone(&tasks)), |panel: &mut RecipePanel, ui| panel.ui(ui), panel);
        ve_theme::setup(&h.ctx);
        h.run_steps(FRAMES);
        Self { h, commands, tasks, modules }
    }

    /// The panel on [CURVE], a table that no recipe made.
    pub(crate) fn new() -> Self {
        let tasks = Arc::new(SettledTasks::new());
        let commands = commands(tasks.clone());
        put_curve(commands.captures().store(), 40);
        Self::on(commands, tasks, CURVE, vec![own()])
    }

    /// [Self::new] in a window with room for the plot of a step.
    pub(crate) fn tall() -> Self {
        Self::tall_with(own())
    }

    /// [Self::tall] with the steps of `module`.
    pub(crate) fn tall_with(module: StepModule) -> Self {
        let tasks = Arc::new(SettledTasks::new());
        let commands = commands(tasks.clone());
        put_curve(commands.captures().store(), 40);
        Self::sized(TALL, (commands, tasks), CURVE, vec![module])
    }

    /// [Self::again] in a window with room for the plot of a step.
    pub(crate) fn again_tall(self, path: &str) -> Self {
        let Self { h, commands, tasks, .. } = self;
        drop(h);
        Self::sized(TALL, (commands, tasks), path, vec![own()])
    }

    pub(crate) fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(FRAMES);
    }

    pub(crate) fn add(&mut self, step: &str) {
        self.h.get_by_label_contains("Add a step").click();
        self.h.run_steps(FRAMES);
        self.click(step);
    }

    pub(crate) fn has(&self, part: &str) -> bool {
        self.h.query_all_by_label_contains(part).next().is_some()
    }

    /// The panel of `path` in the same project, opened anew: it reads what lies there now.
    pub(crate) fn again(self, path: &str) -> Self {
        let Self { h, commands, tasks, .. } = self;
        drop(h);
        Self::on(commands, tasks, path, vec![own()])
    }

    /// Has the recipe run on the table at `path`.
    pub(crate) fn run_on(&mut self, path: &str) {
        self.h.get_by_label_contains("Runs on: ").click();
        self.h.run_steps(FRAMES);
        self.click(path);
    }

    /// What stands in the field `label`.
    fn typed_in(&self, label: &str) -> String {
        self.h.get_by_label(label).value().unwrap_or_default()
    }

    pub(crate) fn is_there(&self, label: &str) -> bool {
        self.h.query_all_by_label(label).next().is_some()
    }

    pub(crate) fn press(&mut self, pos: egui::Pos2, pressed: bool) {
        self.h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        self.h.step();
    }
}

#[test]
fn steps_are_tried_run_and_kept_and_what_they_found_stands_at_them() {
    let mut window = Window::new();
    assert!(window.has("A new recipe on this table"));
    window.add(BASELINE);
    assert!(window.is_there(&format!("1. {BASELINE}")));
    window.click("Try");
    assert!(window.has("The steps ran. Nothing is kept."));
    let store = window.commands.captures().store().clone();
    assert!(store.path_value(RESULT).is_none(), "a try keeps nothing");

    window.click("Run and keep");
    assert!(window.has(&format!("The result is kept as {RESULT}.")));
    assert_eq!(window.h.state_mut().take_kept(), Some(at(RESULT).path));
    let OpenDataset::Table(result) = eventfull_dataset::open(&store, RESULT).expect("it opens") else {
        panic!("a table")
    };
    assert_eq!(result.row_count().get(), 40);

    window.click("Keep the recipe");
    assert!(window.has(&format!("The recipe is kept as {RECIPE}.")));
    assert!(store.path_value(RECIPE).is_some());
}

/// The refusal names the box beside the name, never the parameter of the command.
#[test]
fn a_name_in_use_is_refused_by_the_box_the_person_sees() {
    let mut window = Window::new();
    window.add(BASELINE);
    for (button, replace) in [
        ("Run and keep", "Replace the table there"),
        ("Keep the recipe", "Replace the recipe there"),
    ] {
        window.click(button);
        window.click(button);
        assert!(window.has("Nothing is kept: the name is in use already."), "{button}");
        assert!(window.has(&format!("Tick \"{replace}\"")), "{button}");
        assert!(!window.has("`replace`"), "{button}");
        window.click(replace);
        window.click(button);
        assert!(!window.has("Nothing is kept"), "{button}: the box does what it says");
    }
}

#[test]
fn a_step_moves_by_its_buttons_and_by_a_drag() {
    let mut window = Window::new();
    window.add(SPIKES);
    window.add(BASELINE);
    window.click(&format!("Move 2. {BASELINE} up"));
    assert!(window.is_there(&format!("1. {BASELINE}")) && window.is_there(&format!("2. {SPIKES}")));

    let from = window.h.get_by_label(&format!("Drag 1. {BASELINE}")).rect().center();
    // below the middle of the second step, so after it
    let to = window.h.get_by_label(&format!("Settings of 2. {SPIKES}")).rect().center() + vec2(0.0, 8.0);
    window.h.hover_at(from);
    window.h.run_steps(4);
    window.press(from, true);
    window.h.hover_at(from + vec2(0.0, 12.0));
    window.h.hover_at(to);
    window.h.run_steps(2);
    window.press(to, false);
    window.h.run_steps(FRAMES);
    assert!(window.is_there(&format!("1. {SPIKES}")) && window.is_there(&format!("2. {BASELINE}")));
}

#[test]
fn a_step_that_is_off_is_passed_over_and_no_step_on_runs_nothing() {
    let mut window = Window::new();
    window.add(BASELINE);
    window.click(&format!("1. {BASELINE}"));
    window.click("Try");
    assert!(!window.has("The steps ran"), "no step is on");
    window.add(SPIKES);
    window.click("Try");
    assert!(window.has("The steps ran"));
}

/// The table stays, and so does all that is known of how it was made.
#[test]
fn a_result_whose_module_is_gone_can_not_be_made_again_and_is_not_lost() {
    let mut window = Window::new();
    window.add(BASELINE);
    window.click("Run and keep");
    let Window { h, commands, tasks, .. } = window;
    drop(h);
    commands.use_modules(sw_modules::InUse { steps: Vec::new(), ..sw_modules::InUse::own() });
    let mut window = Window::on(commands, tasks, RESULT, Vec::new());
    assert!(window.has("it cannot be made again"));
    assert!(window.has("The result stays"), "it is told at the step");
    assert!(window.is_there("1. baseline"), "by its id, as no module says its name");
    window.click("Try");
    assert!(!window.has("The steps ran"));
    let store = window.commands.captures().store().clone();
    assert!(eventfull_dataset::open(&store, RESULT).is_ok());

    *window.modules.lock().expect("one at a time") = vec![own()];
    // the panel asks again which modules are in use
    window.h.run_steps(FRAMES * 4);
    assert!(window.is_there(&format!("1. {BASELINE}")), "a module that is back has its step again");
}

/// The first step takes further tables of the project beside the one the recipe runs on, and the result names each.
#[test]
fn a_step_of_a_recipe_takes_several_tables() {
    let mut window = Window::new();
    let store = window.commands.captures().store().clone();
    for path in ["data/scan 2", "data/scan 3"] {
        put_scan(&store, path, ("1/cm", 40));
    }
    // the panel reads the tables of the project again
    let (Window { h, commands, tasks, .. }, modules) = (window, vec![own()]);
    drop(h);
    window = Window::on(commands, tasks, CURVE, modules);
    window.add("Combine repeated scans");
    for path in ["data/scan 2", "data/scan 3"] {
        window.h.get_by_label_contains("Add a table to Scans of 1.").click();
        window.h.run_steps(FRAMES);
        window.click(path);
    }
    window.click("Run and keep");
    assert!(window.has(&format!("The result is kept as {RESULT}.")));
    let run = store.path_value(RESULT).expect("it is there").runs[0];
    assert_eq!(store.run_record(run).expect("a record").inputs.len(), 3);

    window.click("Take data/scan 2 out of 1. Combine repeated scans");
    window.click("Take data/scan 3 out of 1. Combine repeated scans");
    assert!(!window.has("Takes the columns that suit"), "the table on hand alone goes in again");
}

/// The result of one table never takes the place of that of another: its name goes with the table.
#[test]
fn the_name_of_a_result_follows_the_table_and_one_typed_stays() {
    const OTHER: &str = "data/scan 2";
    let mut window = Window::new();
    let store = window.commands.captures().store().clone();
    put_scan(&store, OTHER, ("1/cm", 40));
    window.add(BASELINE);
    window.click("Run and keep");
    let first = store.path_value(RESULT).expect("it is kept").runs;

    window = window.again(RESULT);
    assert_eq!(window.typed_in("Result as"), "curve result", "a result is made again under its own name");
    window.click("Replace the table there");
    window.run_on(OTHER);
    assert_eq!(window.typed_in("Result as"), "scan 2 result");
    window.click("Run and keep");
    assert!(window.has("The result is kept as data/scan 2 result."));
    assert_eq!(store.path_value(RESULT).expect("it is still there").runs, first, "that of the first table stays");

    window.run_on(CURVE);
    assert_eq!(window.typed_in("Result as"), "curve result");
    window.h.get_by_label("Result as").focus();
    window.h.run_steps(2);
    window.h.get_by_label("Result as").type_text("mine");
    window.h.run_steps(FRAMES);
    let typed = window.typed_in("Result as");
    assert!(typed.contains("mine"), "{typed}");
    window.run_on(OTHER);
    assert_eq!(window.typed_in("Result as"), typed);
}
