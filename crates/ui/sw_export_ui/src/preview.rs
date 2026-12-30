//! The preview of an export: what the format does not hold exactly, the file as its format shows it, and what the file
//! says of its origin.

use crate::settings::{GroupForm, has_row};
use egui::{Grid, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use sw_api::sw_exports_api::{ExportFactOwned, ExportFormatOwned, ExportPreviewOwned, ExportShown, ExportUnfitOwned, ExportWaveOwned};
use ve_theme::props::{Facts, hint, notice};
use ve_theme::{Tip, Tokens, Tone};

/// Height of a channel's waveform, in points.
const WAVE_HEIGHT: f32 = 48.0;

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
    body(ui, preview);
    if preview.facts.is_empty() {
        return;
    }
    let head = egui::CollapsingHeader::new("Origin in the file").id_salt("sw_export_ui.origin").show(ui, |ui| {
        facts(ui, "sw_export_ui.facts", preview.facts.iter());
    });
    Tip::new("Origin in the file")
        .text("What the file says of where its data comes from")
        .show(head.header_response);
}

/// The file as it will be, in the way its format shows it.
fn body(ui: &mut Ui, preview: &ExportPreviewOwned) {
    match preview.shown {
        ExportShown::Table if preview.columns.is_empty() => {}
        ExportShown::Table => {
            hint(ui, extent(preview));
            ScrollArea::horizontal().id_salt("sw_export_ui.preview").show(ui, |ui| table(ui, preview));
        }
        ExportShown::Text => text(ui, preview.text.as_str()),
        ExportShown::Sound => {
            says_file(ui, preview);
            for wave in preview.waves.iter() {
                wave_ui(ui, wave);
            }
        }
        ExportShown::Arrays => {
            says_file(ui, preview);
            if !preview.columns.is_empty() {
                hint(ui, "The first values");
                ScrollArea::horizontal().id_salt("sw_export_ui.preview").show(ui, |ui| table(ui, preview));
            }
        }
        ExportShown::Unknown(_) => {
            hint(ui, "This version cannot show the preview of this format.");
        }
        ExportShown::Nothing => unseen(ui, preview),
        ExportShown::HeldBack => {
            hint(
                ui,
                "No preview: the program of this format can open network connections, so it gets the data only once the export starts.",
            );
        }
    }
}

/// A file whose data is not shown: what it will hold, where its format says so.
fn unseen(ui: &mut Ui, preview: &ExportPreviewOwned) {
    if preview.says_file.is_empty() {
        hint(ui, "This format shows no preview: its module does not say what the file will hold.");
    } else {
        says_file(ui, preview);
    }
}

/// The start of a text file, as it will stand in it.
fn text(ui: &mut Ui, text: &str) {
    hint(ui, "The start of the file");
    ScrollArea::horizontal().id_salt("sw_export_ui.preview").show(ui, |ui| {
        let lines = egui::Label::new(RichText::new(text).monospace()).wrap_mode(egui::TextWrapMode::Extend);
        ui.add(lines);
    });
}

/// What the format says of the file: its length, its size.
fn says_file(ui: &mut Ui, preview: &ExportPreviewOwned) {
    facts(ui, "sw_export_ui.file", preview.says_file.iter());
}

/// The course of a channel over the span.
fn wave_ui(ui: &mut Ui, wave: &ExportWaveOwned) {
    let theme = Tokens::of_ui(ui);
    let name = wave.name.as_str();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), WAVE_HEIGHT), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("Waveform of {name}")));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, theme.radius.s, ui.visuals().extreme_bg_color);
    let step = rect.width() / wave.points.len().max(1) as f32;
    let y = |value: i8| rect.center().y - f32::from(value) / f32::from(i8::MAX) * rect.height() / 2.0;
    let stroke = Stroke::new(step.max(1.0), ui.visuals().hyperlink_color);
    for (at, point) in wave.points.iter().enumerate() {
        let x = step.mul_add(at as f32 + 0.5, rect.left());
        // a level that stands still keeps a line one point high
        let (top, bottom) = (y(point.most) - 0.5, y(point.least) + 0.5);
        painter.vline(x, top..=bottom, stroke);
    }
    Tip::new(name)
        .text("The samples over the span; the full height is the largest magnitude in it")
        .show(response);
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

/// Each of `given` with its value and unit.
fn facts<'a>(ui: &mut Ui, salt: &str, given: impl Iterator<Item = &'a ExportFactOwned>) {
    Facts::new(salt).show(ui, |facts| {
        for fact in given {
            let (value, unit) = (fact.value.as_str(), fact.unit.as_str());
            let value = if unit.is_empty() {
                value.to_owned()
            } else {
                format!("{value} {unit}")
            };
            facts.row(fact.name.as_str(), |ui| ui.label(value));
        }
    });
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
