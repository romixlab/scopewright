//! The fields of a packet.
// TODO(NET-6): layers that fold, and the row under the pointer linked with its bytes

use egui::{RichText, Ui};
use sw_net_api::{PacketDetailOwned, PacketRowKind, PacketRowOwned};
use ve_theme::{Tip, Tokens};

/// How far each level is moved in, in points.
const INDENT: f32 = 16.0;

/// Draws the tree of `detail`, the row `chosen` marked; the one clicked, by its place.
// spirit-level: allow(exact-units-plain-number) a place in the list of rows
pub(crate) fn draw(ui: &mut Ui, detail: &PacketDetailOwned, chosen: Option<usize>) -> Option<usize> {
    let mut clicked = None;
    for (at, row) in detail.rows.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add_space(INDENT * f32::from(row.depth.get()));
            let answer = ui.selectable_label(chosen == Some(at), text(ui, row));
            if Tip::new(row.label.as_str()).text(about(row)).show(answer).clicked() {
                clicked = Some(at);
            }
        });
    }
    if !detail.is_whole {
        ui.label("The packet has more fields than fit here.");
    }
    clicked
}

/// What `row` says.
fn text(ui: &Ui, row: &PacketRowOwned) -> RichText {
    let label = row.label.as_str();
    match row.kind {
        PacketRowKind::Layer => RichText::new(label).strong(),
        PacketRowKind::Trouble => RichText::new(format!("damaged: {label}")).color(Tokens::of_ui(ui).colors.crit),
        _ if row.value.is_empty() => RichText::new(label),
        _ => RichText::new(format!("{label}: {}", row.value.as_str())),
    }
}

/// What the tip over `row` says: its name in filters, where it stands, what a click does.
fn about(row: &PacketRowOwned) -> String {
    let name = if row.name.is_empty() {
        String::new()
    } else {
        format!("{} in filters. ", row.name.as_str())
    };
    format!("{name}Byte {}, {} long. A click marks its bytes.", row.at.get(), row.length)
}
