//! A chart of the sciences in the place of a table's plot: chosen, given its inputs, read, saved.

use crate::tiles::{push, shown, table};
use egui::{Key, Ui, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_dataset::{Column, Columns, Conditions, HeldTable, MemoryTable, Role, Values};
use serde_json::{Value, json};
use sw_data_ui::TableTile;
use sw_panels::puck::{Puck, give, given};

const PUSH: Puck = Puck { pan_px_per_s: Vec2::ZERO, zoom_per_s: 4.0 };

type Tile = Harness<'static, TableTile>;

fn numbers(columns: Vec<(Column, Vec<f64>)>) -> MemoryTable {
    let (heads, cells): (Vec<_>, Vec<_>) = columns.into_iter().unzip();
    let cells = cells.into_iter().map(Values::Numbers).collect();
    MemoryTable::new(HeldTable::new(Columns::new(heads).unwrap(), Conditions::default(), cells).unwrap())
}

/// The drop over a resistor of 500 Ω, and the heat in it.
fn resistor() -> MemoryTable {
    numbers(vec![
        (Column::number("load", "mA").role(Role::Independent), vec![1.0, 2.0, 3.0, 4.0]),
        (Column::number("drop", "V"), vec![0.51, 0.99, 1.51, 1.99]),
        (Column::number("heat", "mW"), vec![0.5, 2.0, 4.5, 8.0]),
    ])
}

/// A sweep of a potential there and back.
fn sweep() -> MemoryTable {
    let there = (0..=100).map(|step| f64::from(step) / 100.0);
    let potential: Vec<f64> = there.clone().chain(there.rev()).collect();
    let current = (0..potential.len()).map(|at| if at <= 100 { 1.0 } else { -1.0 }).zip(&potential);
    let current = current.map(|(way, v)| way * (-((v - 0.5 - way * 0.03) / 0.08).powi(2)).exp() * 1e-5).collect();
    numbers(vec![(Column::number("E", "V"), potential), (Column::number("I", "A"), current)])
}

fn tile(source: MemoryTable) -> Tile {
    shown(|reader| TableTile::new(reader, table("run", source)), |tile, ui| tile.ui(ui))
}

/// Opens the menu `name` and takes `entry`.
fn choose(h: &mut Tile, name: &str, entry: &str) {
    h.get_by_label(name).click();
    h.run_steps(4);
    // the head of a column in the rows has the same words
    h.get_by_role_and_label(egui::accesskit::Role::Button, entry).click();
    h.run_steps(6);
}

fn saved(h: &Tile) -> Value {
    serde_json::from_str(h.state().chart()).expect("a document")
}

fn says(h: &Tile, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn a_kind_takes_the_place_of_the_plot_with_its_columns_chosen() {
    let mut h = tile(resistor());
    h.get_by_label("Plot of run");
    assert_eq!(h.state().chart(), "");

    choose(&mut h, "Chart", "Fit");
    assert!(says(&h, "Fit of run"));
    assert!(h.query_by_label("Plot of run").is_none());
    let chart = saved(&h);
    assert_eq!((&chart["kind"], &chart["data"]["table"]), (&json!("fit"), &json!("data/run")));
    assert_eq!((&chart["input"]["x"], &chart["input"]["y"]), (&json!("load"), &json!("drop")));
    assert!(says(&h, "degrees of freedom"), "the values stand beside it");

    choose(&mut h, "Chart", "Plot of columns");
    h.get_by_label("Plot of run");
    assert_eq!(h.state().chart(), "");
}

#[test]
fn a_kind_the_columns_do_not_fit_is_off() {
    let mut h = tile(resistor());
    h.get_by_label("Chart").click();
    h.run_steps(4);
    assert!(h.get_by_label("Impedance").accesskit_node().is_disabled());
    assert!(!h.get_by_label("Fit").accesskit_node().is_disabled());
}

#[test]
fn another_column_takes_a_role_and_a_kind_comes_back_as_it_was_left() {
    let mut h = tile(resistor());
    choose(&mut h, "Chart", "Fit");
    choose(&mut h, "Y", "heat (mW)");
    assert_eq!(saved(&h)["input"]["y"], "heat");
    choose(&mut h, "Model", "power");
    assert_eq!(saved(&h)["input"]["model"], "power");

    choose(&mut h, "Chart", "Distribution");
    assert_eq!(saved(&h)["kind"], "distribution");
    choose(&mut h, "Chart", "Fit");
    assert_eq!(saved(&h)["input"]["y"], "heat");
    assert_eq!(saved(&h)["input"]["model"], "power");
}

#[test]
fn what_the_table_does_not_say_is_asked_for() {
    let mut h = tile(sweep());
    choose(&mut h, "Chart", "Voltammogram");
    assert!(says(&h, "The chart needs Rate, Reference"));
    for (name, text) in [("Rate, V/s", "50 mV/s"), ("Reference", "Ag/AgCl")] {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, name).focus();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, name).type_text(text);
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(4);
    }
    let input = &saved(&h)["input"];
    assert_eq!((&input["rate"], &input["reference"]), (&json!("50 mV/s"), &json!("Ag/AgCl")));
    assert!(!says(&h, "The chart needs"));
    assert!(says(&h, "Voltammogram of run"));
}

#[test]
fn a_wrong_input_is_named_with_the_reason() {
    let mut h = tile(resistor());
    let chart = json!({ "chart": 1, "kind": "fit", "data": { "table": "data/run" }, "input": { "x": "load", "y": "gone" } });
    h.state_mut().set_chart(&chart.to_string());
    h.run_steps(6);
    assert!(says(&h, "No chart. y: `gone` is not known"));
    choose(&mut h, "Y", "drop (V)");
    assert!(!says(&h, "No chart."));
}

#[test]
fn a_chart_that_cannot_be_read_is_kept_and_the_plot_shows() {
    let mut h = tile(resistor());
    let newer = r#"{"chart": 99, "kind": "fit"}"#;
    h.state_mut().set_chart(newer);
    h.run_steps(4);
    assert!(says(&h, "cannot be read"));
    h.get_by_label("Plot of run");
    assert_eq!(h.state().chart(), newer);
    choose(&mut h, "Chart", "Fit");
    assert!(!says(&h, "cannot be read"));
    assert_eq!(saved(&h)["chart"], 1);
}

#[test]
fn the_inputs_fold_away() {
    let mut h = tile(resistor());
    choose(&mut h, "Chart", "Fit");
    h.get_by_label("Fold the inputs").click();
    h.run_steps(4);
    assert!(h.query_by_label("Model").is_none());
    h.get_by_label("Show the inputs").click();
    h.run_steps(4);
    h.get_by_label("Model");
}

/// What passes a filter and what comes back from it, in decibels and degrees.
fn filter() -> MemoryTable {
    numbers(vec![
        (Column::number("f", "MHz").role(Role::Independent), vec![100.0, 200.0, 300.0]),
        (Column::number("S11", "dB"), vec![-20.0, -15.0, -3.0]),
        (Column::number("S11 phase", "\u{b0}"), vec![10.0, 40.0, 80.0]),
        (Column::number("S21", "dB"), vec![-0.1, -0.5, -20.0]),
        (Column::number("S21 phase", "\u{b0}"), vec![-10.0, -50.0, -90.0]),
    ])
}

#[test]
fn a_table_of_s_parameters_is_a_sweep_and_a_smith_chart() {
    let mut h = tile(filter());
    choose(&mut h, "Chart", "S-parameters");
    assert!(says(&h, "S-parameters of run"));
    let input = &saved(&h)["input"];
    assert_eq!((&input["frequency"], &input["curves"][1]["name"]), (&json!("f"), &json!("S21")));
    assert!(h.query_by_label("Touchstone").is_none(), "a table has no file");

    for (name, text) in [("Views", "magnitude"), ("Markers, Hz", "2e8; 2.5e8")] {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, name).focus();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, name).type_text(text);
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(6);
    }
    let input = &saved(&h)["input"];
    assert_eq!(input["views"], json!(["magnitude"]));
    assert_eq!(input["markers"], json!([200_000_000, 250_000_000]));
    assert!(!says(&h, "No chart."));

    choose(&mut h, "Chart", "Smith chart");
    assert!(says(&h, "Smith chart of run"));
    assert_eq!(saved(&h)["input"]["traces"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_table_without_s_parameters_says_why_it_has_no_smith_chart() {
    let mut h = tile(resistor());
    h.get_by_label("Chart").click();
    h.run_steps(4);
    for name in ["S-parameters", "Smith chart"] {
        assert!(h.get_by_label(name).accesskit_node().is_disabled(), "{name}");
    }
}

/// What comes back from a filter, in decibels and degrees.
fn reflection() -> MemoryTable {
    let columns = vec![
        Column::number("f", "MHz").role(Role::Independent),
        Column::number("S11", "dB"),
        Column::number("S11 phase", "\u{b0}"),
    ];
    let cells = [[100.0, 200.0, 300.0], [-20.0, -15.0, -3.0], [10.0, 40.0, 80.0]];
    let cells = cells.map(|cells| Values::Numbers(cells.to_vec())).to_vec();
    MemoryTable::new(HeldTable::new(Columns::new(columns).unwrap(), Conditions::default(), cells).unwrap())
}

/// A chart that is always whole keeps the puck from the others while it is the one used last: nobody moves.
#[test]
fn a_smith_chart_takes_the_puck_and_stays() {
    let mut h = shown(
        |reader| TableTile::new(reader, table("run", reflection())),
        |tile: &mut TableTile, ui: &mut Ui| tile.ui(ui),
    );
    h.get_by_label("Chart").click();
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Smith chart").click();
    h.run_steps(6);
    let before = h.state().chart().to_owned();
    push(&mut h, PUSH);
    assert_eq!(h.state().chart(), before);
    give(&h.ctx, PUSH);
    h.step();
    assert_eq!(given(&h.ctx), None, "it took what was given");
}
