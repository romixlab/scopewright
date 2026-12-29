//! What goes into a step of a recipe: the columns it names, and the tables of the project it takes beside the one on hand.

use crate::draft::Step;
use crate::list::listed;
use crate::tables::{TableList, add_table};
use egui::Ui;
use sw_api::sw_items::recipe::{RecipeInputOwned, RecipeTableOwned};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip};

/// Which tables and columns go into `step`, which is called `name`, and the menus that add one of `tables`. Whether that
/// changed.
pub(crate) fn ui(ui: &mut Ui, step: &mut Step, name: &str, tables: &mut TableList) -> bool {
    let is_changed = named(ui, step, name);
    let mut added = None;
    for (at, takes) in step.offered.takes.iter().enumerate() {
        let label = sw_panels::shown_name(&takes.label);
        let off = step.off_to_add(at);
        let help =
            "Opens the tables of the project. The one chosen goes into the step each time the recipe runs, beside the table on hand.";
        let list = |ui: &mut Ui| tables.ui(ui, "Takes this table into the step.", None, |path| step.off_to_take(at, path));
        let chosen = ui.push_id(("recipe-input", at), |ui| {
            add_table(ui, &format!("Add a table to {label} of {name}"), help, off, list)
        });
        added = added.or(chosen.inner.map(|path| (at, path)));
    }
    let Some((at, path)) = added else {
        return is_changed;
    };
    step.add_table(at, &path) || is_changed
}

/// What the recipe names, with the ways to leave it out. Whether that changed.
fn named(ui: &mut Ui, step: &mut Step, name: &str) -> bool {
    if step.kept.inputs.is_empty() {
        return false;
    }
    let mut is_free = false;
    ui.horizontal_wrapped(|ui| {
        let text = step.kept.inputs.iter().map(input_text).collect::<Vec<_>>().join("; ");
        let line = ui.label(format!("Takes {text}"));
        Tip::new("The columns").text("What goes into the step, by name.").show(line);
        let free = ActionButton::new(
            format!("Let {name} choose"),
            "Forgets the names: the table on hand goes in, with the columns that suit best by role and kind.",
        );
        is_free = ui.add(free).clicked();
    });
    if is_free {
        step.kept.inputs = Default::default();
        return true;
    }
    let of_project = |(at, input): (usize, &RecipeInputOwned)| match &input.table {
        RecipeTableOwned::At(path) => Some((at, sw_panels::shown(path))),
        RecipeTableOwned::OnHand | RecipeTableOwned::Unknown(_) => None,
    };
    let others: Vec<(usize, String)> = step.kept.inputs.iter().enumerate().filter_map(of_project).collect();
    let mut out = None;
    listed(ui, "tables", &others, |ui, (at, path)| {
        ui.horizontal_wrapped(|ui| {
            ui.label(path.as_str());
            let help = "Takes the table out of the step. It stays in the project.";
            if ui.add(ActionButton::icon(ph::X, format!("Take {path} out of {name}"), help)).clicked() {
                out = Some(*at);
            }
        });
    });
    out.is_some_and(|at| step.take_out(at))
}

fn input_text(input: &RecipeInputOwned) -> String {
    let columns: Vec<String> = input.columns.iter().map(|column| sw_panels::shown_name(&column.name)).collect();
    let columns = if columns.is_empty() {
        "the columns that suit".to_owned()
    } else {
        columns.join(", ")
    };
    match &input.table {
        RecipeTableOwned::OnHand => columns,
        RecipeTableOwned::At(path) => format!("{columns} of {}", sw_panels::shown(path)),
        RecipeTableOwned::Unknown(_) => format!("{columns} of a table that a newer version of the app knows"),
    }
}
