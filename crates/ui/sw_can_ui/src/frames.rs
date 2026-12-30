//! The table of frames, as they came or a row per identifier (CAN-5). Only the rows in sight are laid out.

use egui::text::{LayoutJob, TextFormat};
use egui::{ScrollArea, Stroke, TextStyle, Ui};
use serde::{Deserialize, Serialize};
use sw_can::id_text;
use sw_can::table::{Came, Entry, FrameTable, Row};
use sw_dbc::Database;
use ve_theme::{Tip, UiExt as _};
use ww_can_bus::FrameOwned;

/// How the frames are shown; saved with the panel's tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shown {
    /// A row per identifier.
    #[default]
    ByIdentifier,
    /// A row per frame, the last at the end.
    AsTheyCame,
}

/// Draws the choice of what is shown and the counts. True when the person clears the table.
pub(crate) fn bar(ui: &mut Ui, shown: &mut Shown, table: &FrameTable) -> bool {
    ui.horizontal_wrapped(|ui| {
        let by = ui.selectable_value(shown, Shown::ByIdentifier, "By identifier");
        Tip::new("By identifier")
            .text("A row per identifier: its count, its period and its last data")
            .show(by);
        let came = ui.selectable_value(shown, Shown::AsTheyCame, "As they came");
        Tip::new("As they came").text("A row per frame, the last at the end").show(came);
        let clear = Tip::new("Clear").text("Empty the table; the recording keeps its frames").show(ui.button("Clear"));
        if table.lost_count().get() > 0 {
            let lost = ui.label(format!("{} lost", table.lost_count().get()));
            Tip::new("Lost frames")
                .text("Frames that the device or the link dropped since the table was cleared")
                .show(lost);
        }
        if table.unlisted().get() > 0 {
            let more = ui.label(format!("{} without a row", table.unlisted().get()));
            Tip::new("Without a row").text("Frames of identifiers past the most the table lists").show(more);
        }
        clear.clicked()
    })
    .inner
}

/// Draws the rows of `table` as `shown` says, each message by the name that `names` gives it.
pub(crate) fn rows(ui: &mut Ui, shown: Shown, table: &FrameTable, names: Option<&Database>) {
    let name = |frame: &FrameOwned| names.and_then(|names| names.messages.get(&frame.id)).map_or("", |message| message.name.as_str());
    let height = ui.text_style_height(&TextStyle::Monospace);
    match shown {
        Shown::ByIdentifier => {
            let rows: Vec<_> = table.rows().collect();
            ScrollArea::vertical()
                .id_salt("can.ids")
                .auto_shrink(false)
                .show_rows(ui, height, rows.len(), |ui, seen| {
                    for (_, row) in rows.get(seen).unwrap_or_default() {
                        ui.label(identifier(ui, row, name(&row.last.frame)));
                    }
                });
        }
        Shown::AsTheyCame => {
            let entries = table.recent();
            let area = ScrollArea::vertical().id_salt("can.frames").auto_shrink(false).stick_to_bottom(true);
            area.show_rows(ui, height, entries.len(), |ui, seen| {
                for entry in table.recent().skip(seen.start).take(seen.len()) {
                    ui.monospace(match entry {
                        Entry::Frame(came) => frame(came, name(&came.frame)),
                        Entry::Lost(count) => format!("{} frames lost here", count.get()),
                    });
                }
            });
        }
    }
    if table.recent().len() == 0 {
        ui.muted_label("No frame came yet.");
    }
}

fn frame(came: &Came, name: &str) -> String {
    let at = came.at.map_or_else(
        || "no time".to_owned(),
        |at| format!("{}.{:06}", at.get().div_euclid(1_000_000_000), at.get().rem_euclid(1_000_000_000) / 1_000),
    );
    format!("{at:>13}  {}{}{name}", head(&came.frame), hex(&came.frame.data))
}

/// The row of an identifier, the bytes that changed underlined.
fn identifier(ui: &Ui, row: &Row, name: &str) -> LayoutJob {
    let plain = TextFormat::simple(TextStyle::Monospace.resolve(ui.style()), ui.visuals().text_color());
    let line = ui.visuals().widgets.noninteractive.fg_stroke;
    let marked = TextFormat {
        underline: Stroke { color: plain.color, ..line },
        ..plain.clone()
    };
    let mut job = LayoutJob::default();
    let period = row.period.map_or_else(|| "-".to_owned(), |period| format!("{:.1} ms", period.as_secs_f64() * 1e3));
    job.append(&format!("{}{:>8}  {period:>10}  ", head(&row.last.frame), row.count.get()), 0.0, plain.clone());
    for (at, byte) in row.last.frame.data.iter().enumerate() {
        let format = if row.is_changed(at) { &marked } else { &plain };
        job.append(&format!("{byte:02X}"), 0.0, format.clone());
        job.append(" ", 0.0, plain.clone());
    }
    job.append(name, 0.0, plain);
    job
}

/// The identifier and the length of `frame`, in columns.
fn head(frame: &FrameOwned) -> String {
    format!("{:<10}  {:>2}  ", id_text(frame.id), frame.data.len())
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02X} ")).collect()
}
