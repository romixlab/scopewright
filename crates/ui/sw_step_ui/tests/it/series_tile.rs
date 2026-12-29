//! The panel that runs a recipe on many tables (DATA-20): the recipe chosen, the run, what became of each table, and the
//! summary opened again.

use crate::bench::at;
use crate::recipe_tile::{self, BASELINE, RECIPE};
use crate::step_tile::{FRAMES, own, put_scan};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_dataset::{OpenDataset, TableSource as _};
use std::sync::Arc;
use sw_commands::{Commands, SettledTasks};
use sw_recipe_ui::{RecipePanel, SeriesPanel};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

/// Room for the whole panel, so that nothing has to be scrolled to.
const TALL: egui::Vec2 = egui::vec2(1050.0, 1100.0);
const SCANS: [&str; 3] = ["data/oven/scan 1", "data/oven/scan 2", "data/oven/scan 3"];
const SUMMARY: &str = "data/oven/summary";

/// A project with [SCANS] and a recipe of one step at [RECIPE].
fn project() -> (Commands, Arc<SettledTasks>) {
    let mut window = recipe_tile::Window::new();
    window.add(BASELINE);
    window.click("Keep the recipe");
    let recipe_tile::Window { h, commands, tasks, .. } = window;
    drop(h);
    for path in SCANS {
        put_scan(commands.captures().store(), path, ("1/cm", 40));
    }
    (commands, tasks)
}

/// The panel on the tables at `paths` of the project of `commands`.
fn panel(commands: &Commands, tasks: &Arc<SettledTasks>, paths: &[&str]) -> Harness<'static, SeriesPanel> {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let tables = paths.iter().map(|path| at(path).path).collect();
    let panel = SeriesPanel::new(commands.caller().promises(runtime), || vec![own()], tables);
    let mut h = sw_ui_testkit::settled_with(TALL, (manual, Arc::clone(tasks)), |panel: &mut SeriesPanel, ui| panel.ui(ui), panel);
    ve_theme::setup(&h.ctx);
    h.run_steps(FRAMES);
    h
}

fn click<S>(h: &mut Harness<'static, S>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(FRAMES);
}

fn has<S>(h: &Harness<'static, S>, part: &str) -> bool {
    h.query_all_by_label_contains(part).next().is_some()
}

fn choose_recipe(h: &mut Harness<'static, SeriesPanel>) {
    h.get_by_label_contains("Recipe: choose one").click();
    h.run_steps(FRAMES);
    click(h, RECIPE);
}

#[test]
fn a_recipe_runs_on_each_table_and_the_one_that_fails_is_told() {
    let (commands, tasks) = project();
    let store = commands.captures().store().clone();
    let mut h = panel(&commands, &tasks, &[SCANS[0], "data/oven/gone", SCANS[1]]);
    assert!(has(&h, "Runs on 3 tables"));
    click(&mut h, "Run on each");
    assert!(store.path_value(SUMMARY).is_none(), "no recipe is chosen");
    choose_recipe(&mut h);
    assert!(has(&h, &format!("1. {BASELINE}")), "its steps are shown before it runs");
    click(&mut h, "Run on each");
    assert!(has(&h, &format!("The summary is kept as {SUMMARY}.")));
    assert!(has(&h, "2 tables done, 1 failed, 0 not reached."));
    assert!(has(&h, "data/oven/gone: failed."));
    assert!(has(&h, "data/oven/scan 1: done, kept as data/oven/results/scan 1"));
    assert_eq!(h.state_mut().take_kept(), Some(at(SUMMARY).path), "the Data page picks it");
    let OpenDataset::Table(summary) = eventfull_dataset::open(&store, SUMMARY).expect("it opens") else {
        panic!("a table")
    };
    assert_eq!(summary.row_count().get(), 3, "a row for the failed one too");

    click(&mut h, "Run on each");
    assert!(has(&h, "Nothing is kept:"), "a name in use is not taken unasked");
    assert!(has(&h, "Tick \"Replace what is there\""), "the box the person sees");
}

#[test]
fn a_table_is_left_out_and_the_results_are_not_kept() {
    let (commands, tasks) = project();
    let store = commands.captures().store().clone();
    let mut h = panel(&commands, &tasks, &SCANS);
    click(&mut h, "Leave data/oven/scan 2 out");
    assert!(has(&h, "Runs on 2 tables"));
    choose_recipe(&mut h);
    click(&mut h, "Keep the result of each table");
    click(&mut h, "Run on each");
    assert!(has(&h, "2 tables done, 0 failed, 0 not reached."));
    assert!(store.path_value("data/oven/results/scan 1").is_none());
    assert!(store.path_value(SUMMARY).is_some());
}

#[test]
fn a_band_without_a_place_runs_nothing_and_is_named() {
    let (commands, tasks) = project();
    let mut h = panel(&commands, &tasks, &SCANS);
    choose_recipe(&mut h);
    click(&mut h, "Ask for a band");
    h.get_by_label("Name of band 1").focus();
    h.run_steps(2);
    h.get_by_label("Name of band 1").type_text("D");
    h.run_steps(FRAMES);
    click(&mut h, "Run on each");
    assert!(has(&h, "the place of band 1 is not a number."));
    click(&mut h, "Remove band 1");
    click(&mut h, "Run on each");
    assert!(has(&h, "The summary is kept as"));
}

/// The recipe of a summary opens as the run that made it, with all that was asked for.
#[test]
fn a_summary_is_run_again_as_it_was_asked_for() {
    let (commands, tasks) = project();
    let mut h = panel(&commands, &tasks, &SCANS);
    choose_recipe(&mut h);
    click(&mut h, "Run on each");
    assert!(has(&h, "3 tables done"));
    drop(h);

    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let panel = RecipePanel::new(commands.caller().promises(runtime), || vec![own()], at(SUMMARY).path);
    let mut h = sw_ui_testkit::settled_with(TALL, (manual, tasks), |panel: &mut RecipePanel, ui| panel.ui(ui), panel);
    ve_theme::setup(&h.ctx);
    h.run_steps(FRAMES);
    assert!(has(&h, "Runs on 3 tables"), "a run on each, not the steps on one");
    assert!(has(&h, &format!("Recipe: {RECIPE}")));
    click(&mut h, "Replace what is there");
    click(&mut h, "Run on each");
    assert!(has(&h, "3 tables done"));
    assert_eq!(h.state_mut().take_kept(), Some(at(SUMMARY).path));
}

/// With the table of another folder left out, the summary and the results go beside the tables that are left.
#[test]
fn the_names_of_a_series_follow_the_tables_that_are_left() {
    let (commands, tasks) = project();
    let store = commands.captures().store().clone();
    put_scan(&store, "data/late", ("1/cm", 40));
    let mut h = panel(&commands, &tasks, &["data/late", SCANS[0], SCANS[1]]);
    let typed_in = |h: &Harness<'static, SeriesPanel>, label: &str| h.get_by_label(label).value().unwrap_or_default();
    assert_eq!(typed_in(&h, "Summary as"), "summary");
    click(&mut h, "Leave data/late out");
    assert_eq!(typed_in(&h, "Summary as"), "oven/summary");
    assert_eq!(typed_in(&h, "in the folder"), "oven/results");

    let mut h = panel(&commands, &tasks, &["data/late", SCANS[0], SCANS[1]]);
    h.get_by_label("Summary as").focus();
    h.run_steps(2);
    h.get_by_label("Summary as").type_text("mine");
    h.run_steps(FRAMES);
    let typed = typed_in(&h, "Summary as");
    click(&mut h, "Leave data/late out");
    assert_eq!(typed_in(&h, "Summary as"), typed, "a name typed stays");
    assert_eq!(typed_in(&h, "in the folder"), "oven/results", "the other one follows");
}
