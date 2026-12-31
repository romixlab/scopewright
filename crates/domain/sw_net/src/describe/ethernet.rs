//! The header of an Ethernet frame.

use super::{Told, WELL, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{ETHERNET_PATH, Ethernet, ITEMS_CRATE};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: ETHERNET_PATH,
    holds: Holds {
        text: "Ethernet headers",
        hover: "The Ethernet header of each frame that has one.",
    },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::text("source"),
        FieldDef::text("destination"),
        FieldDef::text("type"),
    ],
    about: &[
        ("frame", "The number of the frame it is in."),
        ("source", "Who sent the frame."),
        ("destination", "Whom the frame is for."),
        ("type", "What the frame carries, by its EtherType."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let header = Ethernet::from_ww_bytes(payload).ok()?;
    let line = format!("{} > {}", header.source, header.destination);
    let mut fields = vec![
        ("frame", integer(header.frame.get(), "")),
        ("source", FieldValue::Text(header.source.to_string())),
        ("destination", FieldValue::Text(header.destination.to_string())),
    ];
    fields.extend(header.ether_type.map(|ty| ("type", FieldValue::Text(format!("0x{ty:04x}")))));
    Some(described((line, "Ethernet".to_owned(), WELL), "Ethernet header", fields))
}
