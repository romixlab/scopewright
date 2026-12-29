//! Bands and regions drawn in a step of a recipe (DATA-20): by the pointer in the plot of what the step gets, and typed where
//! there is no plot.

use crate::recipe_tile::{BASELINE, RESULT, Window};
use crate::step_tile::{CURVE, FRAMES};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_dataset::{OpenDataset, TableSource as _};

/// It keeps the rows of the one region that is drawn, and refuses to run without one.
const CUT: &str = "Cut a region out";
/// What it says then.
const UNDRAWN: &str = "Draw the region to keep";
const FROM: &str = "From of the region";
const TO: &str = "To of the region";

impl Window {
    fn open_plot(&mut self, step: &str) {
        self.click(&format!("Open the plot of {step}"));
    }

    /// The number in the field `label`, which has a unit after it.
    fn number(&self, label: &str) -> f64 {
        let text = self.h.get_by_role_and_label(Role::SpinButton, label).value().unwrap_or_default();
        let number = text.split(' ').next().and_then(|number| number.parse().ok());
        number.unwrap_or_else(|| panic!("{label} has no number: {text:?}"))
    }

    /// Types `text` into the field `label` and takes it with Enter.
    fn fill(&mut self, label: &str, text: &str) {
        self.h.get_by_role_and_label(Role::SpinButton, label).click();
        self.h.run_steps(3);
        self.h.event(Event::Text(text.to_owned()));
        self.h.run_steps(2);
        self.h.key_press_modifiers(Modifiers::NONE, Key::Enter);
        self.h.run_steps(FRAMES);
    }

    /// The middle of the handle whose name has `name`.
    fn handle(&self, name: &str) -> Pos2 {
        let mut found = self.h.get_all_by_label_contains(name);
        let found = found.find(|node| node.accesskit_node().role() == Role::Unknown);
        found.unwrap_or_else(|| panic!("no handle {name}")).rect().center()
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.h.hover_at(from);
        self.h.run_steps(2);
        self.press(from, true);
        self.h.hover_at(from.lerp(to, 0.5));
        self.h.hover_at(to);
        self.h.run_steps(2);
        self.press(to, false);
        self.h.run_steps(FRAMES);
    }

    /// How many rows the result has.
    fn result_rows(&self) -> u64 {
        let store = self.commands.captures().store().clone();
        let OpenDataset::Table(result) = eventfull_dataset::open(&store, RESULT).expect("it is kept") else {
            panic!("a table")
        };
        result.row_count().get()
    }
}

/// How many rows of the curve lie from `from` to `to`: it has one at each whole number from 0 to 39.
fn rows_within(from: f64, to: f64) -> u64 {
    (0..40).filter(|at| (from..=to).contains(&f64::from(*at))).count() as u64
}

#[test]
fn a_region_drawn_with_the_pointer_in_a_step_is_what_the_recipe_runs_with() {
    let mut window = Window::tall();
    window.add(CUT);
    window.click("Try");
    assert!(window.has(UNDRAWN), "the step asks for it");
    window.open_plot(&format!("1. {CUT}"));
    window.click("Add region");
    assert!(window.has("1 drawn"));
    assert!(!window.has(UNDRAWN), "another run is not the one that failed");
    let (from, to) = (window.number(FROM), window.number(TO));

    let edge = window.handle("Region 1, upper end");
    window.drag(edge, edge + vec2(120.0, 0.0));
    let wider = window.number(TO);
    assert!(wider > to + 1.0, "from {to} to {wider}");
    assert!((window.number(FROM) - from).abs() < f64::EPSILON, "the other end stays");
    window.click("Undo drawing");
    assert!((window.number(TO) - to).abs() < f64::EPSILON, "the drag is one step");
    window.click("Redo drawing");

    window.click("Run and keep");
    let rows = window.result_rows();
    assert!(rows.abs_diff(rows_within(from, wider)) <= 1, "{rows} rows from {from} to {wider}");
    assert!(rows < 40, "it was cut");
}

/// The setting stands in its row over the plot. No text of it is anywhere, also not among the other settings.
#[test]
fn a_drawn_setting_is_no_field_of_text() {
    let mut window = Window::tall();
    window.add(BASELINE);
    assert!(window.has("0 drawn"), "its row is there before the plot opens");
    window.click(&format!("Settings of 1. {BASELINE}"));
    assert!(!window.has("[]"));
    let fields = window
        .h
        .query_all_by_role(Role::TextInput)
        .chain(window.h.query_all_by_role(Role::MultilineTextInput));
    let texts: Vec<String> = fields.filter_map(|field| field.value()).collect();
    assert!(texts.iter().all(|text| !text.contains('[')), "{texts:?}");
}

/// What the step before made is in the plot of the next one, and follows what is drawn for the one before.
#[test]
fn a_later_step_is_drawn_on_what_the_step_before_made() {
    let mut window = Window::tall();
    window.add(CUT);
    window.open_plot(&format!("1. {CUT}"));
    window.click("Add region");
    window.fill(TO, "30");
    window.fill(FROM, "20");
    window.add(BASELINE);
    window.open_plot(&format!("2. {BASELINE}"));
    assert!(!window.is_there(&format!("Close the plot of 1. {CUT}")), "one plot is open at a time");
    assert!(!window.has("A step before it made nothing"));
    window.click("Add region");
    let (from, to) = (window.number(FROM), window.number(TO));
    assert!(from >= 19.0 && to <= 31.0, "the axis is that of the rows that were kept: {from} to {to}");
    let store = window.commands.captures().store().clone();
    assert!(store.path_value(RESULT).is_none(), "nothing is kept for the plot");
}

/// Without the table of a step nothing drawn for it is lost: its fields take numbers, and the plot comes with the table.
#[test]
fn a_step_before_that_fails_is_named_and_the_drawing_is_typed() {
    let mut window = Window::tall();
    window.add(BASELINE);
    window.open_plot(&format!("1. {BASELINE}"));
    window.click("Add region");
    window.click(&format!("Close the plot of 1. {BASELINE}"));
    window.add(CUT);
    window.click(&format!("Move 2. {CUT} up"));

    window.open_plot(&format!("2. {BASELINE}"));
    assert!(window.has(&format!("A step before it made nothing. 1. {CUT}")), "it says which");
    assert!(window.has(UNDRAWN), "and why");
    assert!(window.has("1 drawn"), "what was drawn stays");
    window.fill(TO, "37.5");
    window.fill(FROM, "33.5");
    assert!((window.number(FROM) - 33.5).abs() < f64::EPSILON);

    window.click(&format!("1. {CUT}"));
    assert!(!window.has("A step before it made nothing"), "one that is off is passed over");
    window.handle("Region 1, lower end");
    window.click("Run and keep");
    assert_eq!(window.result_rows(), 40);
}

#[test]
fn a_drawing_is_a_change_of_the_recipe() {
    let mut window = Window::tall();
    window.add(CUT);
    window.open_plot(&format!("1. {CUT}"));
    window.click("Add region");
    window.click("Keep the recipe");
    let mut window = window.again_tall(crate::recipe_tile::RECIPE);
    assert!(!window.is_there("Leave my changes"));
    assert!(window.has("1 drawn"));
    window.open_plot(&format!("1. {CUT}"));
    assert!(window.has("Choose the table that the recipe runs on"), "a recipe is on no table by itself");
    window.fill(TO, "36");
    assert!(window.is_there("Leave my changes"), "typed without a plot");
    window.run_on(CURVE);
    window.handle("Region 1, upper end: 36");
    window.click("Leave my changes");
    assert!(!window.is_there(&format!("Close the plot of 1. {CUT}")), "the steps are others now");
}

/// A program with the network gets columns by a click alone, also for a plot.
#[test]
fn a_step_before_with_the_network_runs_by_a_click_alone() {
    let mut window = Window::tall_with(crate::step_tile::own().with_network(true));
    window.add("Take spikes away");
    window.add(BASELINE);
    window.open_plot(&format!("2. {BASELINE}"));
    assert!(window.has("A step before it belongs to a program"));
    assert!(window.h.get_by_label("Add region").accesskit_node().is_disabled(), "there is no axis yet");
    window.click("Run the steps before");
    assert!(!window.has("A step before it belongs to a program"));
    window.click("Add region");
    assert!(window.has("1 drawn"));
}
