//! The table of frames, as they came or a row per identifier (CAN-5). Only the rows in sight are laid out.
//!
//! - [by_id]: the rows by identifier, sorted by a click on a head;
//! - [came]: the frames as they came, which follow the end until the person scrolls up;
//! - [below]: what the fold of a row opens: the signals a DBC file names, and the data past the first bytes;
//! - [folds], [columns], [filter]: the lines of rows that are open, the columns, and the fields of the filter.

mod below;
mod by_id;
mod came;
mod columns;
mod filter;
mod folds;

use egui::{ScrollArea, Ui};
use serde::{Deserialize, Serialize};
use sw_can::table::FrameTable;
use sw_dbc::Database;
use ve_theme::{Tip, UiExt as _};
use ww_si::Nanos;

/// How the frames are shown; saved with the panel's tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shown {
    /// A row per identifier.
    #[default]
    ByIdentifier,
    /// A row per frame, the last at the end.
    AsTheyCame,
}

/// What the person set in the table; it lasts until the app closes.
#[derive(Clone, Default)]
struct View {
    filter: filter::Fields,
    by_id: by_id::ById,
    came: came::AsCame,
}

/// Draws the choice of what is shown and the counts. True when the person clears the table; `kept` says why it cannot be cleared.
pub(crate) fn bar(ui: &mut Ui, shown: &mut Shown, table: &FrameTable, kept: Option<&str>) -> bool {
    ui.horizontal_wrapped(|ui| {
        let by = ui.selectable_value(shown, Shown::ByIdentifier, "By identifier");
        Tip::new("By identifier")
            .text("A row per identifier: its count, its period and its last data")
            .show(by);
        let came = ui.selectable_value(shown, Shown::AsTheyCame, "As they came");
        Tip::new("As they came").text("A row per frame, the last at the end").show(came);
        let clear = ui.add_enabled(kept.is_none(), egui::Button::new("Clear"));
        let clear = Tip::new("Clear")
            .text("Empty the table; the recording keeps its frames")
            .off_because(kept)
            .show(clear);
        if table.lost_count().get() > 0 {
            let lost = ui.label(format!("{} lost", table.lost_count().get()));
            Tip::new("Lost frames")
                .text("Frames that the device or the link dropped since the table was cleared")
                .show(lost);
        }
        if table.unlisted().get() > 0 {
            let more = ui.label(format!("{} without a row", table.unlisted().get()));
            Tip::new("Without a row")
                .text("Frames of identifiers past the most the table lists; they show as they came")
                .show(more);
        }
        clear.clicked()
    })
    .inner
}

/// Draws the filter and the rows of `table` as `shown` says, each message by the name that `names` gives it; an empty one
/// says `empty`.
pub(crate) fn rows(ui: &mut Ui, shown: Shown, (table, empty): (&FrameTable, &str), names: Option<&Database>) {
    let id = ui.scope_id().with("can.table");
    // taken out while it is drawn, as the drawing needs the context too
    let mut view = ui.data_mut(|data| core::mem::take(data.get_temp_mut_or_default::<View>(id)));
    ui.horizontal_wrapped(|ui| {
        let off = (shown == Shown::AsTheyCame).then_some("The filter chooses among the rows by identifier");
        view.filter.ui(ui, off);
        if shown == Shown::AsTheyCame {
            view.came.strip(ui);
        }
    });
    if table.recent().len() == 0 {
        view.came.follow();
        ui.muted_label(empty);
    } else {
        // a narrow panel scrolls sideways, the heads with their columns
        ScrollArea::horizontal().id_salt("can.across").auto_shrink(false).show(ui, |ui| match shown {
            Shown::ByIdentifier => view.by_id.ui(ui, table, &view.filter.filter(), names),
            Shown::AsTheyCame => view.came.ui(ui, table, names),
        });
    }
    ui.data_mut(|data| data.insert_temp(id, view));
}

/// A time of the device in seconds, to the microsecond.
fn time_text(at: Option<Nanos<i64>>) -> String {
    at.map_or_else(
        || "no time".to_owned(),
        |at| format!("{}.{:06}", at.get().div_euclid(1_000_000_000), at.get().rem_euclid(1_000_000_000) / 1_000),
    )
}

/// Bytes in hex, a space between two.
fn hex(data: &[u8]) -> String {
    let bytes: Vec<_> = data.iter().map(|byte| format!("{byte:02X}")).collect();
    bytes.join(" ")
}
