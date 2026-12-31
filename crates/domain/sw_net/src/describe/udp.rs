//! The header of a UDP datagram.

use super::{Told, WELL, described, integer};
use sw_describe::{Description, FieldDef, Holds, Linked};
use sw_net_items::{ITEMS_CRATE, UDP_PATH, Udp};
use ww_api::prelude::DeserializeShrinkWrap as _;

/// Bytes of the header itself.
const HEADER: u16 = 8;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: UDP_PATH,
    holds: Holds { text: "UDP headers", hover: "The UDP header of each datagram." },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::integer("stream", ""),
        FieldDef::integer("source port", ""),
        FieldDef::integer("destination port", ""),
        FieldDef::integer("length", "B"),
    ],
    about: &[
        ("frame", "The number of the frame it is in."),
        ("stream", "The number of its connection among those of UDP, from 0."),
        ("source port", "The port of who sent it."),
        ("destination port", "The port of whom it is for."),
        ("length", "How long it says it is, its header of 8 bytes included."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let header = Udp::from_ww_bytes(payload).ok()?;
    let data = header.length.get().saturating_sub(HEADER);
    let line = format!("{} > {}, {data} B", header.source_port, header.destination_port);
    let mut fields = vec![("frame", integer(header.frame.get(), ""))];
    fields.extend(header.stream.map(|stream| ("stream", integer(stream.get().into(), ""))));
    fields.push(("source port", integer(header.source_port.into(), "")));
    fields.push(("destination port", integer(header.destination_port.into(), "")));
    fields.push(("length", integer(header.length.get().into(), "B")));
    Some(described((line, "UDP".to_owned(), WELL), "UDP header", fields))
}
