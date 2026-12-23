//! The commander's drawing: the choice of the view, the bar with Add and Save, and a row per transaction with its
//! fields, Send, Remove and the answer of its last send.

use crate::panel::Ask;
use crate::rows::{Kind, Last, Row, reply_text};
use egui::{Button, ComboBox, Grid, Response, ScrollArea, TextEdit, Ui, WidgetInfo, WidgetType, vec2};
use sw_i2c::Reply;
use ve_theme::UiExt as _;
use ve_theme::props::Segmented;

/// Width of the name field, in points.
const NAME_WIDTH: f32 = 120.0;
/// Width of the address field, in points.
const ADDR_WIDTH: f32 = 48.0;
/// Width of the bytes field, in points.
const BYTES_WIDTH: f32 = 140.0;
/// Width of the length field, in points.
const LEN_WIDTH: f32 = 36.0;

/// Names the control `response`, a `kind`, `name` for screen readers and tests: "Send row 1".
pub(crate) fn name(response: &Response, kind: WidgetType, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}

/// What the commander shows of its bus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum View {
    /// The rows, each a transaction.
    #[default]
    Transactions,
    /// The registers of a chip.
    Registers,
}

/// The choice of the view.
pub(crate) fn views(ui: &mut Ui, view: &mut View) {
    Segmented::new(view)
        .item(View::Transactions, "Transactions", "Reads and writes you put together, saved for this bus")
        .item(View::Registers, "Registers", "The registers of a chip by name: read them, change their bits")
        .show(ui);
}

/// The bar over the rows: Add, Undo remove of the row `removed` last, Save and whether the rows are saved.
pub(crate) fn bar(ui: &mut Ui, (rows, removed): (&[Row], Option<&Row>), read: bool, unsaved: bool, asks: &mut Vec<Ask>) {
    if ui.button("Add").on_hover_text("Add a transaction to the end of the list").clicked() {
        asks.push(Ask::Add);
    }
    if undo_button(ui, removed).clicked() {
        asks.push(Ask::UndoRemove);
    }
    if save_button(ui, rows, read, unsaved).clicked() {
        asks.push(Ask::Save);
    }
    if unsaved {
        ui.muted_label("unsaved").on_hover_text("The rows differ from the list saved for this bus");
    }
}

/// Undo remove, which puts back the row `removed` last.
fn undo_button(ui: &mut Ui, removed: Option<&Row>) -> Response {
    let undo = ui.add_enabled(removed.is_some(), Button::new("Undo remove"));
    match removed {
        Some(row) if row.name.trim().is_empty() => undo.on_hover_text("Put the row removed last back where it stood"),
        Some(row) => undo.on_hover_text(format!("Put the row {} back where it stood", row.name.trim())),
        None => undo.on_disabled_hover_text("No row was removed"),
    }
}

/// Save, usable once the saved list was `read` and the rows are `unsaved` and each names a transaction.
fn save_button(ui: &mut Ui, rows: &[Row], read: bool, unsaved: bool) -> Response {
    let list = crate::rows::list(rows);
    let save = ui.add_enabled(read && unsaved && list.is_ok(), Button::new("Save"));
    match (&list, read, unsaved) {
        (_, false, _) => save.on_disabled_hover_text("The saved list was not read yet"),
        (_, true, false) => save.on_disabled_hover_text("The rows are the list saved for this bus"),
        (Err(why), true, true) => save.on_disabled_hover_text(format!("Not every row names a transaction: {why}")),
        (Ok(_), true, true) => save.on_hover_text("Save the rows as this bus's list, for the next session"),
    }
}

/// The rows; `up` when the bus can be sent to.
pub(crate) fn rows(ui: &mut Ui, rows: &mut [Row], up: bool, asks: &mut Vec<Ask>) {
    if rows.is_empty() {
        ui.muted_label("No transactions: Add one.");
        return;
    }
    ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        Grid::new("i2c-rows").striped(true).show(ui, |ui| {
            header(ui);
            for (row, at) in rows.iter_mut().zip(1u32..) {
                self::row(ui, row, at, up, asks);
                ui.end_row();
            }
        });
    });
}

fn header(ui: &mut Ui) {
    ui.label("Name").on_hover_text("What the transaction is called; saved with it");
    ui.label("Address").on_hover_text("The chip's address in hex: 0x68 is 7-bit, 0x068 10-bit");
    ui.label("Kind").on_hover_text("What the transaction does on the bus");
    ui.label("Bytes")
        .on_hover_text("The bytes written, in hex: a write's data, a write-read's register");
    ui.label("Length").on_hover_text("How many bytes a read reads");
    ui.label("");
    ui.label("");
    ui.label("Answer").on_hover_text("What the last send came to");
    ui.end_row();
}

/// The text field `field` of row `at`, usable when `enabled`.
fn field(ui: &mut Ui, text: &mut String, (field, at): (&str, u32), width: f32, enabled: bool, about: &str) {
    // A grid's cell is as wide as its column was, so the field asks for its width as a minimum.
    let edit = ui.add_enabled(enabled, TextEdit::singleline(text).min_size(vec2(width, 0.0)).desired_width(width));
    name(&edit, WidgetType::TextEdit, &format!("{field} of row {at}"));
    edit.on_hover_text(about)
        .on_disabled_hover_text(format!("A transaction of this kind has no {}", field.to_lowercase()));
}

fn row(ui: &mut Ui, row: &mut Row, at: u32, up: bool, asks: &mut Vec<Ask>) {
    field(ui, &mut row.name, ("Name", at), NAME_WIDTH, true, "What the transaction is called: WHO_AM_I");
    field(ui, &mut row.addr, ("Address", at), ADDR_WIDTH, true, "The chip's address in hex: 0x68");
    kind(ui, row, at);
    let bytes_about = "The bytes written, in hex: 75 or 0x75, 0x01";
    field(ui, &mut row.bytes, ("Bytes", at), BYTES_WIDTH, row.kind.writes(), bytes_about);
    field(ui, &mut row.len, ("Length", at), LEN_WIDTH, row.kind.reads(), "How many bytes to read, in decimal");
    let valid = row.transaction();
    let send = ui.add_enabled(up && valid.is_ok(), Button::new("Send"));
    name(&send, WidgetType::Button, &format!("Send row {at}"));
    let send = match &valid {
        Err(why) => send.on_disabled_hover_text(format!("The row names no transaction: {why}")),
        Ok(_) if !up => send.on_disabled_hover_text("The bus cannot be reached"),
        Ok(_) => send.on_hover_text("Send the transaction to the chip now"),
    };
    if send.clicked() {
        asks.push(Ask::Send(row.id));
    }
    // spirit-level: allow(ui-destructive-unconfirmed) the bar's Undo remove puts the row back
    let remove = ui.button("Remove").on_hover_text("Take the row out of the list; Undo remove puts it back");
    name(&remove, WidgetType::Button, &format!("Remove row {at}"));
    if remove.clicked() {
        asks.push(Ask::Remove(row.id));
    }
    answer(ui, row.last.as_ref(), row.kind);
}

fn kind(ui: &mut Ui, row: &mut Row, at: u32) {
    let combo = ComboBox::from_id_salt(("i2c-kind", row.id))
        .selected_text(row.kind.label())
        .show_ui(ui, |ui| {
            for kind in Kind::ALL {
                ui.selectable_value(&mut row.kind, kind, kind.label()).on_hover_text(kind.about());
            }
        })
        .response;
    name(&combo, WidgetType::ComboBox, &format!("Kind of row {at}"));
    combo.on_hover_text(row.kind.about());
}

/// The answer of the last send: the bytes read or "done" in green, a NACK or a bus error in orange, a failed
/// request in red.
fn answer(ui: &mut Ui, last: Option<&Last>, kind: Kind) {
    let colors = ui.tokens().colors.clone();
    match last {
        None => ui.muted_label("not sent").on_hover_text("The row was not sent yet"),
        Some(Last::Waiting { .. }) => ui.spinner().on_hover_text("Waiting for the device's answer"),
        Some(Last::Replied(reply @ Reply::Done(_))) => ui
            .colored_label(colors.good, reply_text(reply, kind))
            .on_hover_text("The chip's answer: the bytes read in hex"),
        Some(Last::Replied(reply)) => ui
            .colored_label(colors.warn, reply_text(reply, kind))
            .on_hover_text("The bus answered with an error: a NACK means no chip acknowledged"),
        Some(Last::Failed(why)) => ui.colored_label(colors.crit, why).on_hover_text("The request failed before the bus"),
    };
}
