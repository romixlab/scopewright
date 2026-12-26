//! What was read from a chart: values with their errors, tables of them, and what was taken for granted.

use egui::{Grid, Ui};
use sw_chart_tables::{Made, ReadCell, ReadTable, TableChart};
use sw_panels::shown;
use ve_basics::fold_rest;
use ve_chart::Unit;
use ve_theme::props::{Facts, hint};
use ve_theme::{ActionButton, UiExt as _};

/// The rows of a table that show before the rest goes under a fold.
const ROWS: usize = 8;

/// The values of `made`, which `chart` describes.
pub(super) fn ui(ui: &mut Ui, made: &Made, chart: &TableChart) {
    ui.horizontal_wrapped(|ui| {
        if ui.add(ActionButton::new("Copy the values", "Copies all that was read, as text.")).clicked() {
            ui.ctx().copy_text(made.read.text());
        }
        let about = "Copies the chart as the JSON that the commands charts.read and charts.draw take.";
        if ui.add(ActionButton::new("Copy as JSON", about)).clicked() {
            ui.ctx().copy_text(chart.json());
        }
    });
    Facts::new("kind facts").show(ui, |facts| {
        for fact in &made.read.facts {
            facts.fact(shown(&fact.name), shown(&fact.text), "");
        }
    });
    for (number, table) in made.read.tables.iter().enumerate() {
        ui.push_id(("kind table", number), |ui| listed(ui, table));
    }
    for note in &made.notes {
        ui.label(shown(note));
    }
    if !made.assumed.is_empty() {
        ui.muted_label("Taken where no input says it:");
        for assumed in &made.assumed {
            hint(ui, shown(assumed));
        }
    }
}

/// A table of what was read, its first rows and the rest under a fold.
fn listed(ui: &mut Ui, table: &ReadTable) {
    ui.strong(shown(&table.name));
    let (first, rest) = table.rows.split_at(table.rows.len().min(ROWS));
    rows(ui, table, first);
    if !rest.is_empty() {
        fold_rest(ui, "rest", format!("{} more rows", rest.len()), |ui| rows(ui, table, rest));
    }
    if table.left_out > 0 {
        let least = table.rows.len();
        hint(
            ui,
            format!("There are {} beyond the first {least}. Settings that read fewer show them.", table.left_out),
        );
    }
}

fn rows(ui: &mut Ui, table: &ReadTable, rows: &[Vec<ReadCell>]) {
    Grid::new(("rows", rows.len())).striped(true).show(ui, |ui| {
        for column in &table.columns {
            ui.muted_label(column.name);
        }
        ui.end_row();
        for row in rows {
            for (column, cell) in table.columns.iter().zip(row) {
                ui.label(match cell {
                    ReadCell::Number(value) => Unit::new(column.unit.as_str()).text(*value),
                    ReadCell::Text(text) => shown(text),
                    ReadCell::None => String::new(),
                });
            }
            ui.end_row();
        }
    });
}
