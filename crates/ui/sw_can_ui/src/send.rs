//! The send bar: a frame typed in hex, and Send (CAN-7).

use crate::draft::Draft;
use egui::{Button, Checkbox, Response, Role, TextEdit, Ui, WidgetInfo};
use ve_theme::Tip;

/// Width of the identifier's field, in points.
const ID_WIDTH: f32 = 80.0;
/// Width of the data's field, in points.
const DATA_WIDTH: f32 = 240.0;
/// What the button for periodic frames says until it works.
const EVERY_OFF: &str = "Periodic frames are not supported yet";

/// Draws the bar over `draft`; `busy` says why nothing can be sent now. True when the person sends.
pub(crate) fn bar(ui: &mut Ui, draft: &mut Draft, busy: Option<&str>) -> bool {
    ui.horizontal_wrapped(|ui| {
        let id = ui.add(TextEdit::singleline(&mut draft.id).desired_width(ID_WIDTH).hint_text("ID, hex"));
        named(&id, "Identifier");
        Tip::new("Identifier").text("The identifier of the frame in hex: 123").show(id);
        let extended = ui.add(Checkbox::new(&mut draft.is_extended, "29-bit"));
        Tip::new("29-bit")
            .text("Send an extended frame, whose identifier has 29 bits instead of 11")
            .show(extended);
        let data = ui.add(TextEdit::singleline(&mut draft.data).desired_width(DATA_WIDTH).hint_text("data, hex: 01 a0 ff"));
        named(&data, "Data");
        Tip::new("Data").text("The bytes of the frame in hex; more than 8 go as a CAN FD frame").show(data);
        let wrong = draft.frame().err();
        let why = busy.map(str::to_owned).or(wrong);
        let send = ui.add_enabled(why.is_none(), Button::new("Send"));
        let send = Tip::new("Send").text("Send the frame once on the bus").off_because(why).show(send);
        // TODO(CAN-7): send the frame again and again by session.can.send_every, and list the timers that run
        let every = ui.add_enabled(false, Button::new("Send every…"));
        Tip::new("Send every")
            .text("Send the frame again and again")
            .off_because(Some(EVERY_OFF))
            .show(every);
        send.clicked()
    })
    .inner
}

/// Names the field `response` for screen readers and tests.
fn named(response: &Response, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(Role::TextInput, response.enabled(), name));
}
