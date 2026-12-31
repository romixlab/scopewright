//! The header of an IPv4 packet.

use super::{Told, WELL, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{IPV4_PATH, ITEMS_CRATE, Ipv4};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: IPV4_PATH,
    holds: Holds {
        text: "IPv4 headers",
        hover: "The IPv4 header of each packet that has one.",
    },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::text("source"),
        FieldDef::text("destination"),
        FieldDef::integer("protocol", ""),
        FieldDef::integer("ttl", ""),
        FieldDef::integer("length", "B"),
        FieldDef::integer("id", ""),
        FieldDef::integer("fragment offset", "B"),
        FieldDef::flag("more fragments"),
    ],
    about: &[
        ("frame", "The number of the frame it is in."),
        ("source", "Who sent the packet."),
        ("destination", "Whom the packet is for."),
        ("protocol", "What it carries, by the number of the protocol: 6 is TCP, 17 is UDP."),
        ("ttl", "The routers it may still pass."),
        ("length", "How long it says it is, its header included."),
        ("id", "The number its fragments share."),
        ("fragment offset", "Where this fragment begins in the whole packet."),
        ("more fragments", "Whether more fragments follow this one."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let header = Ipv4::from_ww_bytes(payload).ok()?;
    let line = format!("{} > {}, protocol {}", header.source, header.destination, header.protocol);
    let mut fields = vec![
        ("frame", integer(header.frame.get(), "")),
        ("source", FieldValue::Text(header.source.to_string())),
        ("destination", FieldValue::Text(header.destination.to_string())),
        ("protocol", integer(header.protocol.into(), "")),
        ("ttl", integer(header.ttl.into(), "")),
        ("length", integer(header.length.get().into(), "B")),
        ("id", integer(header.id.into(), "")),
    ];
    if header.more_fragments || header.fragment_offset.get() > 0 {
        fields.push(("fragment offset", integer(header.fragment_offset.get().into(), "B")));
        fields.push(("more fragments", FieldValue::Flag(header.more_fragments)));
    }
    Some(described((line, "IPv4".to_owned(), WELL), "IPv4 header", fields))
}
