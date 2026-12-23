//! The commander's drawing: the choice of the view, the bar with Add and Save, and a row per transaction with its
//! fields, Send, Remove and the answer of its last send.

use crate::panel::Ask;
use crate::rows::{Kind, Last, Row, reply_text};
use egui::{Button, ComboBox, Grid, Response, ScrollArea, TextEdit, Ui, WidgetInfo, WidgetType, vec2};
use sw_i2c::Reply;
use ve_theme::props::Segmented;
use ve_theme::{Tip, UiExt as _};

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
    let add = Tip::new("Add").text("Add a transaction to the end of the list").show(ui.button("Add"));
    if add.clicked() {
        asks.push(Ask::Add);
    }
    if undo_button(ui, removed).clicked() {
        asks.push(Ask::UndoRemove);
    }
    if save_button(ui, rows, read, unsaved).clicked() {
        asks.push(Ask::Save);
    }
    if unsaved {
        Tip::new("Unsaved")
            .text("The rows differ from the list saved for this bus")
            .show(ui.muted_label("unsaved"));
    }
}

/// Undo remove, which puts back the row `removed` last.
fn undo_button(ui: &mut Ui, removed: Option<&Row>) -> Response {
    let about = match removed.map(|row| row.name.trim()) {
        None | Some("") => "Put the row removed last back where it stood".to_owned(),
        Some(name) => format!("Put the row {name} back where it stood"),
    };
    let undo = ui.add_enabled(removed.is_some(), Button::new("Undo remove"));
    Tip::new("Undo remove")
        .text(about)
        .off_because(removed.is_none().then_some("No row was removed"))
        .show(undo)
}

/// Save, usable once the saved list was `read` and the rows are `unsaved` and each names a transaction.
fn save_button(ui: &mut Ui, rows: &[Row], read: bool, unsaved: bool) -> Response {
    let list = crate::rows::list(rows);
    let why = match (&list, read, unsaved) {
        (_, false, _) => Some("The saved list was not read yet".to_owned()),
        (_, true, false) => Some("The rows are the list saved for this bus".to_owned()),
        (Err(why), true, true) => Some(format!("Not every row names a transaction: {why}")),
        (Ok(_), true, true) => None,
    };
    let save = ui.add_enabled(why.is_none(), Button::new("Save"));
    Tip::new("Save")
        .text("Save the rows as this bus's list, for the next session")
        .off_because(why)
        .show(save)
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
    let mut head = |name: &str, about: &str| {
        Tip::new(name).text(about).show(ui.label(name));
    };
    head("Name", "What the transaction is called; saved with it");
    head("Address", "The chip's address in hex: 0x68 is 7-bit, 0x068 10-bit");
    head("Kind", "What the transaction does on the bus");
    head("Bytes", "The bytes written, in hex: a write's data, a write-read's register");
    head("Length", "How many bytes a read reads");
    ui.label("");
    ui.label("");
    Tip::new("Answer").text("What the last send came to").show(ui.label("Answer"));
    ui.end_row();
}

/// The text field `field` of row `at`, usable when `enabled`.
fn field(ui: &mut Ui, text: &mut String, (field, at): (&str, u32), width: f32, enabled: bool, about: &str) {
    // A grid's cell is as wide as its column was, so the field asks for its width as a minimum.
    let edit = ui.add_enabled(enabled, TextEdit::singleline(text).min_size(vec2(width, 0.0)).desired_width(width));
    name(&edit, WidgetType::TextEdit, &format!("{field} of row {at}"));
    let why = (!enabled).then(|| format!("A transaction of this kind has no {}", field.to_lowercase()));
    Tip::new(field).text(about).off_because(why).show(edit);
}

fn row(ui: &mut Ui, row: &mut Row, at: u32, up: bool, asks: &mut Vec<Ask>) {
    field(ui, &mut row.name, ("Name", at), NAME_WIDTH, true, "What the transaction is called: WHO_AM_I");
    field(ui, &mut row.addr, ("Address", at), ADDR_WIDTH, true, "The chip's address in hex: 0x68");
    kind(ui, row, at);
    let bytes_about = "The bytes written, in hex: 75 or 0x75, 0x01";
    field(ui, &mut row.bytes, ("Bytes", at), BYTES_WIDTH, row.kind.writes(), bytes_about);
    field(ui, &mut row.len, ("Length", at), LEN_WIDTH, row.kind.reads(), "How many bytes to read, in decimal");
    let valid = row.transaction();
    let why = match &valid {
        Err(why) => Some(format!("The row names no transaction: {why}")),
        Ok(_) => (!up).then(|| "The bus cannot be reached".to_owned()),
    };
    let send = ui.add_enabled(why.is_none(), Button::new("Send"));
    name(&send, WidgetType::Button, &format!("Send row {at}"));
    let send = Tip::new("Send").text("Send the transaction to the chip now").off_because(why).show(send);
    if send.clicked() {
        asks.push(Ask::Send(row.id));
    }
    // spirit-level: allow(ui-destructive-unconfirmed) the bar's Undo remove puts the row back
    let remove = ui.button("Remove");
    let remove = Tip::new("Remove").text("Take the row out of the list; Undo remove puts it back").show(remove);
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
                let option = ui.selectable_value(&mut row.kind, kind, kind.label());
                Tip::new(kind.label()).text(kind.about()).show(option);
            }
        })
        .response;
    name(&combo, WidgetType::ComboBox, &format!("Kind of row {at}"));
    Tip::new("Kind").value(row.kind.label()).text(row.kind.about()).show(combo);
}

/// The answer of the last send: the bytes read or "done" in green, a NACK or a bus error in orange, a failed
/// request in red.
fn answer(ui: &mut Ui, last: Option<&Last>, kind: Kind) {
    let colors = ui.tokens().colors.clone();
    let (shown, about) = match last {
        None => (ui.muted_label("not sent"), "The row was not sent yet"),
        Some(Last::Waiting { .. }) => (ui.spinner(), "Waiting for the device's answer"),
        Some(Last::Replied(reply @ Reply::Done(_))) => {
            (ui.colored_label(colors.good, reply_text(reply, kind)), "The chip's answer: the bytes read in hex")
        }
        Some(Last::Replied(reply)) => (
            ui.colored_label(colors.warn, reply_text(reply, kind)),
            "The bus answered with an error: a NACK means no chip acknowledged",
        ),
        Some(Last::Failed(why)) => (ui.colored_label(colors.crit, why), "The request failed before the bus"),
    };
    Tip::new("Answer").text(about).show(shown);
}
