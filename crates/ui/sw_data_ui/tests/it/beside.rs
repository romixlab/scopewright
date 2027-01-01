//! Curves of other tables in the plot of a table, scales and shifts, and what a layout keeps of them (DATA-5).

use crate::entry::{COLD, GAIN, Project};
use crate::tiles::{area, ink, inked, palette};
use egui::accesskit::Role;
use egui::{Color32, Rect, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::{Value, json};
use sw_data_ui::{EntryPanel, EntryWidget};

type Tile = Harness<'static, EntryPanel>;

const ADD: &str = "Add a curve of another table";
/// The one curve added, as the legend calls it at its values.
const LOSS: &str = "runs/cold, loss";

/// `gain` from 0 to 4 dB over `level`, and beside it `loss` from 0 to 8 dB, and `load` in amperes.
fn project() -> Project {
    let project = Project::new();
    for (path, column, count) in [
        (GAIN, ("gain", "dB"), 5),
        (COLD, ("loss", "dB"), 9),
        ("data/runs/load", ("load", "A"), 3),
    ] {
        project.begin_over_level(path, column, count).finish().expect("whole");
    }
    project
}

/// Clicks the button `name`; the heads of the rows have the same words as an entry of a menu.
fn press(h: &mut Tile, name: &str) {
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(8);
}

fn has(h: &Tile, name: &str) -> bool {
    h.query_by_role_and_label(Role::Button, name).is_some()
}

fn is_off(h: &Tile, name: &str) -> bool {
    h.get_by_role_and_label(Role::Button, name).accesskit_node().is_disabled()
}

/// Whether something in `ink` reaches over more than a quarter of the width of `area`.
fn runs_along(h: &Tile, area: Rect, ink: Color32) -> bool {
    let places: Vec<f32> = inked(h, area, ink).iter().map(|at| at.x).collect();
    let ends = (places.iter().copied().reduce(f32::min), places.iter().copied().reduce(f32::max));
    matches!(ends, (Some(left), Some(right)) if right - left > area.width() / 4.0)
}

/// How many curves are in the plot, by their colours. Each goes along its rows; the sign of one in the legend, which
/// lies in the plot too and stays for a curve that is hidden or gone, is short.
fn drawn(h: &Tile) -> usize {
    let area = area(h, "gain");
    palette(h).series.map(ink).into_iter().filter(|ink| runs_along(h, area, *ink)).count()
}

/// The tile of `gain` with `loss` in its plot.
fn with_loss(project: &Project) -> Tile {
    let mut h = project.tile_kept(GAIN, String::new());
    for name in [ADD, "On the left axis", "runs/cold", "loss (dB)"] {
        press(&mut h, name);
    }
    h
}

/// The document that the layout keeps of the plot.
fn kept(h: &Tile) -> Value {
    serde_json::from_str(h.state().plot()).expect("a document")
}

#[test]
fn a_curve_of_another_table_is_added_hidden_and_taken_out() {
    let project = project();
    let mut h = with_loss(&project);
    assert!(has(&h, "gain") && has(&h, LOSS), "the legend names both");
    assert_eq!(drawn(&h), 2);
    press(&mut h, LOSS);
    press(&mut h, "Hide");
    assert!(has(&h, "runs/cold, loss, hidden"));
    assert_eq!(drawn(&h), 1);
    press(&mut h, "runs/cold, loss, hidden");
    press(&mut h, "Show");
    assert_eq!(drawn(&h), 2);
    press(&mut h, LOSS);
    press(&mut h, "Remove");
    assert!(!has(&h, LOSS));
    assert_eq!(drawn(&h), 1);
    assert_eq!(h.state().plot(), "", "it is the plot that the table opens with");
}

/// The tables that stand in the menu now.
fn listed(h: &Tile) -> usize {
    let entries = h.query_all_by_label_contains("runs/t");
    entries.filter(|node| node.accesskit_node().role() == Role::Button).count()
}

#[test]
fn the_menu_of_many_tables_is_high_and_finds_one() {
    let project = project();
    for at in 0..32 {
        let table = project.begin_over_level(&format!("data/runs/t{at:02}"), ("loss", "dB"), 3);
        table.finish().expect("whole");
    }
    let mut h = project.tile_kept(GAIN, String::new());
    press(&mut h, ADD);
    press(&mut h, "On the left axis");
    assert!(listed(&h) > 15, "{} of 32 lie in the window", listed(&h));
    h.get_by_role_and_label(Role::TextInput, "Find a table").click();
    h.run_steps(8);
    h.event(egui::Event::Text("T17".to_owned()));
    h.run_steps(8);
    assert_eq!(listed(&h), 1, "a click into the field leaves the menu open");
    press(&mut h, "runs/t17");
    press(&mut h, "loss (dB)");
    assert!(has(&h, "runs/t17, loss"));
    assert!(h.query_by_label("Find a table").is_none(), "the choice closes the menu");
}

#[test]
fn a_table_in_another_unit_is_off_on_the_axis_and_goes_on_the_free_one() {
    let project = project();
    let mut h = project.tile_kept(GAIN, String::new());
    press(&mut h, ADD);
    press(&mut h, "On the left axis");
    assert!(is_off(&h, "runs/load"), "it stays in sight");
    assert!(!is_off(&h, "runs/cold"));
    press(&mut h, "On the right axis");
    press(&mut h, "runs/load");
    press(&mut h, "load (A)");
    assert!(has(&h, "runs/load, load"));
    assert_eq!(drawn(&h), 2);
}

#[test]
fn curves_get_the_same_height_are_stacked_and_put_back() {
    let project = project();
    let mut h = with_loss(&project);
    assert!(is_off(&h, "Reset"));
    press(&mut h, "Same height");
    assert!(has(&h, "gain (x 2)") && has(&h, LOSS), "4 dB is drawn as high as 8 dB");
    press(&mut h, "Stack");
    assert!(has(&h, "gain (x 2)") && has(&h, "runs/cold, loss (+ 8.4 dB)"));
    press(&mut h, "Reset");
    assert!(has(&h, "gain") && has(&h, LOSS));
    assert!(is_off(&h, "Reset"));
}

#[test]
fn a_scaled_curve_says_its_scale_and_its_true_value() {
    let project = project();
    let mut h = with_loss(&project);
    press(&mut h, "Same height");
    // the last row of gain: 4 V, 4 dB drawn at 8; both axes fit 0 to 8 with a twentieth beside it
    let area = area(&h, "gain");
    let share = |value: f32| (value + 0.4) / 8.8;
    h.hover_at(pos2(area.left() + share(4.0) * area.width(), area.bottom() - share(8.0) * area.height()));
    h.run_steps(8);
    assert!(h.query_all_by_label_contains("gain (x 2) 4 dB").next().is_some());
}

#[test]
fn one_axis_with_one_curve_has_nothing_to_level() {
    let project = project();
    let h = project.tile_kept(GAIN, String::new());
    assert!(is_off(&h, "Same height") && is_off(&h, "Stack") && is_off(&h, "Reset"));
    assert!(!is_off(&h, ADD));
}

#[test]
fn a_layout_keeps_the_curves_and_their_scales() {
    let project = project();
    let mut h = with_loss(&project);
    press(&mut h, "Same height");
    let saved = kept(&h);
    assert_eq!(saved["curves"][0]["factor"], json!(2.0));
    assert_eq!(saved["curves"][1]["table"], json!(COLD));
    let again = project.tile_kept(GAIN, saved.to_string());
    assert!(has(&again, "gain (x 2)") && has(&again, LOSS));
    assert_eq!(drawn(&again), 2);
    assert_eq!(kept(&again), saved);
}

#[test]
fn an_older_layout_opens_the_plot_of_the_table() {
    let widget: EntryWidget = serde_json::from_value(json!({ "path": GAIN, "chart": "" })).expect("an older tile");
    assert_eq!(serde_json::to_value(&widget).expect("saved")["plot"], json!(""));
    let project = project();
    let h = project.tile_kept(GAIN, String::new());
    assert_eq!(drawn(&h), 1);
}

#[test]
fn a_plot_of_a_later_version_is_kept_and_named() {
    let project = project();
    let later = r#"{"plot":99}"#;
    let mut h = project.tile_kept(GAIN, later.to_owned());
    h.get_by_label_contains("The plot saved with this tile cannot be read");
    assert_eq!(h.state().plot(), later);
    press(&mut h, ADD);
    assert_eq!(h.state().plot(), later, "a menu changes nothing");
}

#[test]
fn a_deleted_table_is_named_as_gone_and_comes_back() {
    let project = project();
    let mut h = with_loss(&project);
    project.remove_at(COLD);
    project.changed(&mut h);
    assert!(has(&h, "runs/cold, loss, gone"));
    h.get_by_label_contains("Its table is gone from the project.");
    assert_eq!(drawn(&h), 1);
    let again = project.tile_kept(GAIN, h.state().plot().to_owned());
    assert!(has(&again, "runs/cold, loss, gone"), "the layout keeps it too");
    project.begin_over_level(COLD, ("loss", "dB"), 9).finish().expect("whole");
    project.changed(&mut h);
    assert!(has(&h, LOSS));
    assert_eq!(drawn(&h), 2);
}
