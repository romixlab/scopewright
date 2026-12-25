//! The first rows of the text as the choices read them.

use super::columns_ui::kind_label;
use super::controls::{cell, row_height};
use super::read::Read;
use egui::{Label, RichText, ScrollArea, Ui};
use sw_data_api::PreviewRowOwned;
use ve_theme::props::{hint, notice};
use ve_theme::{Tip, Tokens, Tone, UiExt as _};

/// How many rows are in view at once.
const ROWS_IN_VIEW: usize = 8;
/// Width of the line's number, in points.
const LINE_WIDTH: f32 = 52.0;
/// Width of a cell, in points; a longer text is cut, and its tooltip has it whole.
const CELL_WIDTH: f32 = 110.0;

/// Draws the first rows; `is_reading` while newer ones are on their way.
pub(super) fn show(ui: &mut Ui, read: &Read, is_reading: bool) {
    let count = read.rows().len();
    let rows = if count == 1 {
        "The first row".to_owned()
    } else {
        format!("The first {count} rows")
    };
    // the line keeps its place, so nothing below it jumps while rows are read
    hint(ui, if is_reading { format!("{rows}. Reading them again") } else { rows });
    match read.refused() {
        0 => {}
        1 => says_refused(ui, "1 cell does not fit its column and would be missing in the table. It is struck through."),
        refused => {
            let says = format!("{refused} cells do not fit their column and would be missing in the table. They are struck through.");
            says_refused(ui, &says);
        }
    }
    let left_out = read.left_out().get();
    if left_out > 0 {
        let all = read.columns().len();
        let says = format!("The rows show the first columns only, {left_out} are left out. The list above has all {all}.");
        hint(ui, format!("{says} Cells refused in those left out are not counted."));
    }
    if read.rows().is_empty() {
        hint(ui, "No row was found. Look at the line of the first row.");
        return;
    }
    let height = row_height(ui);
    let space = Tokens::of_ui(ui).space;
    ScrollArea::horizontal().id_salt("sw_import_ui.across").show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = space.xs;
        names(ui, read);
        let area = ScrollArea::vertical()
            .id_salt("sw_import_ui.rows")
            .max_height((height + space.xs) * ROWS_IN_VIEW as f32);
        area.show_rows(ui, height, count, |ui, seen| {
            for row in read.rows().get(seen).unwrap_or_default() {
                line(ui, read, row);
            }
        });
    });
}

fn says_refused(ui: &mut Ui, text: &str) {
    notice(ui, Tone::Warn, text);
}

/// The names above the cells, those of columns left out muted.
fn names(ui: &mut Ui, read: &Read) {
    let shown = read.rows().first().map_or(0, |row| row.cells.len());
    ui.horizontal(|ui| {
        cell(ui, LINE_WIDTH, |ui| {
            Tip::new("Line")
                .text("The line of the text a row begins at, 1 the first")
                .show(ui.muted_label("Line"));
        });
        for column in read.columns().iter().take(shown) {
            let name = sw_panels::shown_name(&column.name);
            let label = if column.unit.is_empty() {
                name.clone()
            } else {
                format!("{name}, {}", sw_panels::shown_name(&column.unit))
            };
            let text = if column.is_kept {
                RichText::new(label).strong()
            } else {
                RichText::new(label).weak()
            };
            let about = if column.is_kept { "" } else { " It is not kept." };
            cell(ui, CELL_WIDTH, |ui| {
                let label = ui.add(Label::new(text).truncate());
                Tip::new(name).text(format!("Read as: {}.{about}", kind_label(column.kind))).show(label);
            });
        }
    });
}

fn line(ui: &mut Ui, read: &Read, row: &PreviewRowOwned) {
    let crit = Tone::Crit.ink(&Tokens::of_ui(ui));
    ui.horizontal(|ui| {
        cell(ui, LINE_WIDTH, |ui| ui.muted_label(row.line.get().saturating_add(1).to_string()));
        for (value, column) in row.cells.iter().zip(read.columns()) {
            let shown = sw_panels::shown(value.text.as_str());
            let is_refused = value.is_refused && column.is_kept;
            let text = RichText::new(shown.as_str()).monospace();
            let text = match (is_refused, column.is_kept) {
                (true, _) => text.color(crit).strikethrough(),
                (false, true) => text,
                (false, false) => text.weak(),
            };
            cell(ui, CELL_WIDTH, |ui| {
                let label = ui.add(Label::new(text).truncate());
                let about = if is_refused {
                    format!("It does not fit \"{}\" and would be missing in the table", kind_label(column.kind))
                } else {
                    "As the text has it, at most its first 64 bytes".to_owned()
                };
                Tip::new(shown).text(about).show(label);
            });
        }
    });
}
