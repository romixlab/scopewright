//! A connection.

use super::{Told, WELL, WRONG, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{CONNECTION_PATH, Connection, ConnectionState, ITEMS_CRATE, Side};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: CONNECTION_PATH,
    holds: Holds {
        text: "connections",
        hover: "All the traffic between two endpoints, from its first packet to its last.",
    },
    fields: &[
        FieldDef::text("protocol"),
        FieldDef::integer("stream", ""),
        FieldDef::text("a"),
        FieldDef::text("b"),
        FieldDef::text("opened by"),
        FieldDef::text("state"),
        FieldDef::integer("packets from a", ""),
        FieldDef::integer("bytes from a", "B"),
        FieldDef::integer("packets from b", ""),
        FieldDef::integer("bytes from b", "B"),
    ],
    about: &[
        ("protocol", "TCP or UDP."),
        ("stream", "Its number among the connections of its protocol, from 0."),
        ("a", "Its lower endpoint, by address, then by port."),
        ("b", "Its other endpoint."),
        ("opened by", "Which end opened it; left out where the capture began in the middle of it."),
        ("state", "How far it got in what was captured."),
        ("packets from a", "The packets that a sent."),
        ("bytes from a", "The data in them, without any header."),
        ("packets from b", "The packets that b sent."),
        ("bytes from b", "The data in them, without any header."),
    ],
    tell,
    row: Some(row),
};

fn tell(payload: &[u8]) -> Option<Description> {
    let connection = Connection::from_ww_bytes(payload).ok()?;
    let Connection { protocol, stream, a, b, opened_by, from_a, from_b, state } = connection;
    let packets = from_a.packets.get().saturating_add(from_b.packets.get());
    let bytes = from_a.bytes.get().saturating_add(from_b.bytes.get());
    let line = format!("{protocol} {a} - {b}, {packets} packets, {bytes} B");
    let mut fields = vec![
        ("protocol", FieldValue::Text(protocol.to_string())),
        ("stream", integer(stream.get().into(), "")),
        ("a", FieldValue::Text(a.to_string())),
        ("b", FieldValue::Text(b.to_string())),
    ];
    let opener = match opened_by {
        Some(Side::A) => Some("a"),
        Some(Side::B) => Some("b"),
        Some(Side::Unknown(_)) | None => None,
    };
    fields.extend(opener.map(|end| ("opened by", FieldValue::Text(end.to_owned()))));
    fields.extend(state_text(state).map(|state| ("state", FieldValue::Text(state.to_owned()))));
    fields.push(("packets from a", integer(from_a.packets.get(), "")));
    fields.push(("bytes from a", integer(from_a.bytes.get(), "B")));
    fields.push(("packets from b", integer(from_b.packets.get(), "")));
    fields.push(("bytes from b", integer(from_b.bytes.get(), "B")));
    let class = if state == ConnectionState::Reset { WRONG } else { WELL };
    Some(described((line, protocol.to_string(), class), "Connection", fields))
}

/// The row of a connection: a lane has one for each, though two of them do not overlap.
fn row(payload: &[u8]) -> Option<String> {
    let Connection { protocol, a, b, .. } = Connection::from_ww_bytes(payload).ok()?;
    Some(format!("{protocol} {a} - {b}"))
}

/// `state` in a word; `None` for a protocol without states.
fn state_text(state: ConnectionState) -> Option<&'static str> {
    match state {
        ConnectionState::Opening => Some("opening"),
        ConnectionState::Open => Some("open"),
        ConnectionState::Closing => Some("closing"),
        ConnectionState::Closed => Some("closed"),
        ConnectionState::Reset => Some("reset"),
        ConnectionState::Stateless | ConnectionState::Unknown(_) => None,
    }
}
