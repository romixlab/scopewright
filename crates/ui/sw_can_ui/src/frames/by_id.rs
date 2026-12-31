//! A row per identifier, sorted by a click on a head.

use super::below::{Below, NOTHING, message, name};
use super::columns::{Column, Grid, Line, bytes, changes, mono};
use super::folds::Folds;
use super::{hex, time_text};
use egui::{ScrollArea, Ui};
use std::collections::BTreeSet;
use sw_can::id_text;
use sw_can::table::{Filter, FrameTable, Order, Row};
use sw_dbc::Database;
use ve_theme::{Tip, UiExt as _};
use ww_can_bus::CanId;

const IDENTIFIER: usize = 0;
const LENGTH: usize = 1;
const RECEIVED: usize = 2;
const EVERY: usize = 3;
const CHANGE: usize = 4;
const DATA: usize = 5;
const MESSAGE: usize = 6;

/// The columns, in the order of the places above.
const COLUMNS: [Column; 7] = [
    Column {
        head: "Identifier",
        about: "The identifier in hex: 3 digits for 11 bits, 8 for 29. A click sorts by it.",
        chars: 12.0,
        order: Some(Order::Identifier),
    },
    Column {
        head: "Length",
        about: "How many bytes of data the last frame has.",
        chars: 8.0,
        order: None,
    },
    Column {
        head: "Count",
        about: "How many frames came since the table was cleared. A click puts the most first.",
        chars: 10.0,
        order: Some(Order::Count),
    },
    Column {
        head: "Period",
        about: "The time between the last two frames. A click puts the shortest first.",
        chars: 13.0,
        order: Some(Order::Period),
    },
    Column {
        head: "Last change",
        about: "When the data last changed, in seconds: of the device's clock, or since the first frame of a recorded track. A click puts the newest first.",
        chars: 15.0,
        order: Some(Order::Change),
    },
    Column {
        head: "Data",
        about: "The bytes of the last frame in hex. One that changed is underlined; its tooltip says what it was.",
        chars: 26.0,
        order: None,
    },
    Column {
        head: "Message",
        about: "The name a DBC file gives the identifier.",
        chars: 20.0,
        order: None,
    },
];

/// What the person set for the rows by identifier.
#[derive(Clone, Default)]
pub(super) struct ById {
    order: Order,
    open: BTreeSet<CanId>,
}

impl ById {
    /// Draws the rows of `table` that `filter` lets through.
    pub(super) fn ui(&mut self, ui: &mut Ui, table: &FrameTable, filter: &Filter, names: Option<&Database>) {
        let grid = Grid::new(ui, &COLUMNS);
        grid.widen(ui);
        if let Some(order) = grid.heads(ui, Some(self.order)) {
            self.order = order;
        }
        let rows = table.listed(filter, self.order, |id| name(names, id));
        if rows.is_empty() {
            ui.muted_label("No identifier passes the filter.");
            return;
        }
        let open = rows.iter().enumerate().filter(|(_, (id, _))| self.open.contains(id));
        let folds = Folds::new(rows.len(), open.map(|(at, (_, row))| (at, Below::new(&row.last.frame, names).lines())));
        let mut toggled = None;
        ScrollArea::vertical()
            .id_salt("can.ids")
            .auto_shrink(false)
            .show_rows(ui, grid.height, folds.total(), |ui, seen| {
                for line in seen {
                    let at = folds.at(line);
                    let Some((id, row)) = rows.get(at.row) else { continue };
                    match at.below {
                        Some(below) => Below::new(&row.last.frame, names).ui(ui, (&grid, DATA), (line, below), Some(row)),
                        None => {
                            if self.row(ui, &grid, line, (*id, row), names) {
                                toggled = Some(*id);
                            }
                        }
                    }
                }
            });
        if let Some(id) = toggled
            && !self.open.remove(&id)
        {
            self.open.insert(id);
        }
    }

    /// Draws the row of an identifier as the line `nth`. True when its fold was clicked.
    fn row(&self, ui: &mut Ui, grid: &Grid, nth: usize, (id, row): (CanId, &Row), names: Option<&Database>) -> bool {
        let (text, data) = (id_text(id), &row.last.frame.data);
        let period = row.period.map_or_else(|| "-".to_owned(), |period| format!("{:.1} ms", period.as_secs_f64() * 1e3));
        let of = name(names, id);
        let whole = format!("{text} {of}, {} frames, {period}, {}", row.count.get(), hex(data));
        let line = grid.line(ui, nth, &whole);
        let why = (Below::new(&row.last.frame, names).lines() == 0).then_some(NOTHING);
        let fold = ui.scope_id().with(("can.id.fold", id.is_extended(), id.raw()));
        let is_clicked = grid.fold(ui, line, fold, (format!("Fold of {text}").as_str(), self.open.contains(&id), why));

        let kind = if id.is_extended() {
            "An identifier of 29 bits"
        } else {
            "An identifier of 11 bits"
        };
        Tip::new("Identifier").text(kind).show(grid.cell(ui, line, IDENTIFIER, mono(text)));
        let length = grid.cell(ui, line, LENGTH, mono(format!("{:>2}", data.len())));
        let before = row.before.as_ref().map(|before| before.data.len()).filter(|before| *before != data.len());
        let about = before.map_or_else(|| "Bytes of data".to_owned(), |before| format!("Bytes of data; the frame before had {before}"));
        Tip::new("Length").text(about).show(length);
        let count = grid.cell(ui, line, RECEIVED, mono(format!("{:>8}", row.count.get())));
        Tip::new("Count").text("Frames since the table was cleared").show(count);
        let about = if row.period.is_some() {
            "The time from the frame before to the last one"
        } else {
            "Not known: it takes two frames with times and no loss between them"
        };
        Tip::new("Period").text(about).show(grid.cell(ui, line, EVERY, mono(format!("{period:>11}"))));
        let change = grid.cell(ui, line, CHANGE, mono(format!("{:>13}", time_text(row.changed_at))));
        Tip::new("Last change")
            .text("When a frame last differed from the one before it, in seconds: of the device's clock, or since the first frame of a recorded track")
            .show(change);
        let shown = bytes(ui, data, 0, Some(row));
        Tip::new("Data").text(changes(row, 0)).show(grid.cell(ui, line, DATA, shown));
        message_cell(ui, (grid, MESSAGE), line, names, id);
        is_clicked
    }
}

/// Draws the name of the message of `id` in the column `at` of `line`, where `names` has one.
pub(super) fn message_cell(ui: &mut Ui, (grid, at): (&Grid, usize), line: Line, names: Option<&Database>, id: CanId) {
    let Some(message) = message(names, id) else { return };
    let about = if message.comment.is_empty() {
        "The message of this identifier in the DBC file"
    } else {
        message.comment.as_str()
    };
    let shown = grid.cell(ui, line, at, mono(&message.name));
    Tip::new(message.name.as_str()).text(about).show(shown);
}
