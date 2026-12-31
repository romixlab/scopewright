//! A captured frame.

use super::{Told, WELL, WRONG, described, integer};
use crate::line::Line;
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{FRAME_PATH, Frame, ITEMS_CRATE};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: FRAME_PATH,
    holds: Holds {
        text: "packets",
        hover: "Each frame of the capture, at the time the capture gives it.",
    },
    fields: &[
        FieldDef::integer("number", ""),
        FieldDef::text("protocol"),
        FieldDef::text("source"),
        FieldDef::text("destination"),
        FieldDef::integer("length", "B"),
        FieldDef::integer("captured", "B"),
        FieldDef::text("link"),
        FieldDef::integer("interface", ""),
        FieldDef::text("interface_name"),
        FieldDef::text("comment"),
    ],
    about: &[
        ("number", "Its number in the capture, from 1."),
        ("protocol", "The innermost layer that was read."),
        ("source", "Who sent it: the innermost address that was read."),
        ("destination", "Whom it is for: the innermost address that was read."),
        ("length", "How long it was on the wire."),
        ("captured", "How much of it the capture kept."),
        ("link", "What its bytes begin with."),
        ("interface", "The interface it was captured on, as the file counts them from 0."),
        ("interface_name", "The name of that interface, where the file says it."),
        ("comment", "What people noted on it."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let frame = Frame::from_ww_bytes(payload).ok()?;
    let line = Line::of(&frame);
    let class = if line.is_damaged { WRONG } else { WELL };
    let mut fields = vec![
        ("number", integer(frame.number.get(), "")),
        ("protocol", FieldValue::Text(line.protocol.clone())),
    ];
    let ends = [("source", &line.source), ("destination", &line.destination)];
    fields.extend(
        ends.into_iter()
            .filter(|(_, end)| !end.is_empty())
            .map(|(name, end)| (name, FieldValue::Text(end.clone()))),
    );
    fields.push(("length", integer(frame.length.get().into(), "B")));
    fields.push(("captured", integer(frame.data.len() as u64, "B")));
    fields.push(("link", FieldValue::Text(frame.link.to_string())));
    fields.push(("interface", integer(frame.interface.into(), "")));
    let texts = [
        ("interface_name", frame.interface_name.as_ref().map(|name| name.to_string())),
        ("comment", frame.comment.as_ref().map(|comment| comment.to_string())),
    ];
    fields.extend(texts.into_iter().filter_map(|(name, text)| Some((name, FieldValue::Text(text?)))));
    let told = format!("{} {}", line.protocol, line.info);
    Some(described((told.trim_end().to_owned(), line.protocol, class), "Packet", fields))
}
