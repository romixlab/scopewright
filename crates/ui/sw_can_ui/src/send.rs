//! The send bar: a frame typed in hex, sent once or on a timer (CAN-7).

use crate::draft::Draft;
use egui::{Button, Checkbox, Response, Role, TextEdit, Ui, WidgetInfo};
use ve_theme::Tip;

/// Width of the identifier's field, in points.
const ID_WIDTH: f32 = 80.0;
/// Width of the data's field, in points.
const DATA_WIDTH: f32 = 240.0;
/// Width of the field of the time, in points: "3599999 ms" fits.
const EVERY_WIDTH: f32 = 88.0;

/// What the person asks of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The frame once.
    Once,
    /// The frame again and again.
    Every,
}

/// Draws the bar over `draft` in the row of `ui`; `busy` says why nothing can be sent now.
pub(crate) fn bar(ui: &mut Ui, draft: &mut Draft, busy: Option<&str>) -> Option<Asked> {
    fields(ui, draft);
    let why = busy.map(str::to_owned).or_else(|| draft.frame().err());
    let send = ui.add_enabled(why.is_none(), Button::new("Send"));
    let send = Tip::new("Send").text("Send the frame once on the bus").off_because(why.clone()).show(send);
    let why = why.or_else(|| draft.every().err());
    let every = ui.add_enabled(why.is_none(), Button::new("Send every"));
    let every = Tip::new("Send every")
        .text("Send the frame now and again after each time beside, until it is stopped below or this panel is closed")
        .off_because(why)
        .show(every);
    let time = ui.add(TextEdit::singleline(&mut draft.every).desired_width(EVERY_WIDTH).hint_text("100 ms"));
    name(&time, Role::TextInput, "Time between sends");
    if time.lost_focus() {
        draft.settle_every();
    }
    Tip::new("Time between sends")
        .text("From 1 ms to 1 h: 250 ms, 2 s, 1 min. A bare number is in milliseconds")
        .show(time);
    if send.clicked() {
        Some(Asked::Once)
    } else {
        every.clicked().then_some(Asked::Every)
    }
}

/// The fields of the frame.
fn fields(ui: &mut Ui, draft: &mut Draft) {
    let id = ui.add(TextEdit::singleline(&mut draft.id).desired_width(ID_WIDTH).hint_text("ID, hex"));
    name(&id, Role::TextInput, "Identifier");
    Tip::new("Identifier").text("The identifier of the frame in hex: 123").show(id);
    let extended = ui.add(Checkbox::new(&mut draft.is_extended, "29-bit"));
    Tip::new("29-bit")
        .text("Send an extended frame, whose identifier has 29 bits instead of 11")
        .show(extended);
    let data = ui.add(TextEdit::singleline(&mut draft.data).desired_width(DATA_WIDTH).hint_text("data, hex: 01 a0 ff"));
    name(&data, Role::TextInput, "Data");
    Tip::new("Data").text("The bytes of the frame in hex; more than 8 go as a CAN FD frame").show(data);
}

/// Names the control `response`, a `kind`, for screen readers and tests.
pub(crate) fn name(response: &Response, kind: Role, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}
