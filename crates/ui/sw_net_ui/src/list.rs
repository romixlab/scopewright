//! The packets, a row each.
// TODO(NET-6): columns that sort and resize, the rows linked with the timeline, and a list that reads on as it is scrolled

use crate::model::{Asked, STEP, Shown};
use egui::{Grid, RichText, Ui};
use sw_api::sw_capture_api::ItemPlace;
use sw_net_api::PacketLineOwned;
use ve_theme::{Tip, Tokens};

/// The columns: what each is called and what it says.
const COLUMNS: [(&str, &str); 6] = [
    ("No.", "The number of the packet in the capture, from 1."),
    ("Source", "Who sent it: the innermost address that was read."),
    ("Destination", "Whom it is for: the innermost address that was read."),
    ("Protocol", "The innermost layer that was read."),
    ("Length", "How long it was on the wire, in bytes."),
    ("Info", "What it says in a few words."),
];

/// Draws `packets`, `selected` marked; the one clicked.
pub(crate) fn draw(ui: &mut Ui, packets: &[PacketLineOwned], selected: Option<ItemPlace>) -> Option<ItemPlace> {
    let mut clicked = None;
    Grid::new("packets").num_columns(COLUMNS.len()).striped(true).show(ui, |ui| {
        for (name, about) in COLUMNS {
            Tip::new(name).text(about).show(ui.strong(name));
        }
        ui.end_row();
        for line in packets {
            let number = ui.selectable_label(selected == Some(line.packet), line.number.get().to_string());
            let number = Tip::new("Packet").text("A click shows its fields and its bytes.").show(number);
            if number.clicked() {
                clicked = Some(line.packet);
            }
            for text in [&line.source, &line.destination, &line.protocol] {
                ui.label(text.as_str());
            }
            ui.label(line.length.to_string());
            ui.label(info(ui, line));
            ui.end_row();
        }
    });
    clicked
}

/// What `line` says; a damaged packet says so in a word too.
fn info(ui: &Ui, line: &PacketLineOwned) -> RichText {
    if line.is_damaged {
        RichText::new(format!("damaged: {}", line.info.as_str())).color(Tokens::of_ui(ui).colors.crit)
    } else {
        RichText::new(line.info.as_str())
    }
}

/// What stands below the packets: that there are none, or the button that shows more of them.
pub(crate) fn end(ui: &mut Ui, shown: &Shown, next: &mut Asked) {
    if shown.has_more {
        let label = format!("Show {} more", STEP.get());
        let more = ui.button(label);
        if Tip::new("More packets").text("Reads the next packets that pass the filter.").show(more).clicked() {
            next.wanted = next.wanted.saturating_add(STEP);
        }
    } else if shown.packets.is_empty() {
        ui.label("No packet passes the filter.");
    }
}
