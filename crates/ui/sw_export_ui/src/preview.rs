//! The preview of an export: what the format does not hold exactly, the first rows as the file will hold them, and
//! what the file says of its origin.

use crate::settings::{GroupForm, has_row};
use egui::{Grid, RichText, ScrollArea, Ui};
use sw_api::sw_session_api::{ExportFormatOwned, ExportPreviewOwned, ExportUnfitOwned};
use ve_theme::props::{Facts, hint, notice};
use ve_theme::{Tip, Tokens, Tone};

/// Draws `preview` of an export to `format`; `groups` are the settings groups with rows.
pub(crate) fn show(ui: &mut Ui, preview: &ExportPreviewOwned, (groups, format): (&[GroupForm], &ExportFormatOwned)) {
    let has_row = |unfit: &ExportUnfitOwned| has_row(unfit, groups, format);
    // What is said of a setting with a row stands there.
    if let Some(refused) = preview.says_refused.as_ref().filter(|unfit| !has_row(unfit)) {
        notice(ui, Tone::Crit, refused.reason.as_str());
    }
    for unfit in preview.dropped.iter().filter(|unfit| !has_row(unfit)) {
        let (group, field) = (unfit.group.as_str(), unfit.field.as_str());
        notice(ui, Tone::Warn, format!("{group}, {field}: {}", unfit.reason.as_str()));
    }
    for loss in preview.says_losses.iter() {
        notice(ui, Tone::Warn, loss.as_str());
    }
    if preview.columns.is_empty() {
        return;
    }
    hint(ui, extent(preview));
    ScrollArea::horizontal().id_salt("sw_export_ui.preview").show(ui, |ui| table(ui, preview));
    if preview.facts.is_empty() {
        return;
    }
    let head = egui::CollapsingHeader::new("Origin in the file").id_salt("sw_export_ui.origin").show(ui, |ui| {
        Facts::new("sw_export_ui.facts").show(ui, |facts| {
            for fact in preview.facts.iter() {
                let (value, unit) = (fact.value.as_str(), fact.unit.as_str());
                let value = if unit.is_empty() {
                    value.to_owned()
                } else {
                    format!("{value} {unit}")
                };
                facts.row(fact.name.as_str(), |ui| ui.label(value));
            }
        });
    });
    Tip::new("Origin in the file")
        .text("What the file says of where its data comes from")
        .show(head.header_response);
}

/// How much of the export the preview shows: "First 12 of 2049 rows, 3 columns".
fn extent(preview: &ExportPreviewOwned) -> String {
    let (rows, columns) = (preview.rows.len(), preview.columns.len());
    let rows = match preview.rows_total.map(|total| total.get()) {
        Some(total) if total > rows as u64 => format!("First {rows} of {total} rows"),
        Some(total) => format!("All {total} rows"),
        None => format!("First {rows} rows"),
    };
    let total = preview.columns_total.get();
    if u64::from(total) > columns as u64 {
        format!("{rows}, first {columns} of {total} columns")
    } else {
        format!("{rows}, {total} columns")
    }
}

/// The rows under the names of their columns.
fn table(ui: &mut Ui, preview: &ExportPreviewOwned) {
    let gap = Tokens::of_ui(ui).space;
    Grid::new("sw_export_ui.rows").striped(true).spacing([gap.l, gap.xs]).show(ui, |ui| {
        for column in preview.columns.iter() {
            let (name, unit) = (column.name.as_str(), column.unit.as_str());
            let about = match (column.about.as_str(), unit) {
                (about, "") => about.to_owned(),
                (about, unit) => format!("{about} In {unit}."),
            };
            Tip::new(name).text(about).show(ui.strong(name));
        }
        ui.end_row();
        for row in preview.rows.iter() {
            for cell in row.cells.iter() {
                ui.label(RichText::new(cell.as_ref().map_or("", |cell| cell.as_str())).monospace());
            }
            ui.end_row();
        }
    });
}
