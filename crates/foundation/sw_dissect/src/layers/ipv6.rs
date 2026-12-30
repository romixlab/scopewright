//! IPv6 with its extension headers (RFC 8200).

use crate::{Claim, Dissector, Field, Layer, Next, Stop, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::IPV6_PATH;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("ipv6", ItemType::linked(ITEMS_CRATE, IPV6_PATH));

static VERSION: Field = Field::new("ipv6.version", "Version", ValueKind::Number);
static TRAFFIC_CLASS: Field = Field::new("ipv6.tclass", "Traffic class", ValueKind::Hex);
static FLOW: Field = Field::new("ipv6.flow", "Flow label", ValueKind::Hex);
static PAYLOAD_LENGTH: Field = Field::new("ipv6.plen", "Payload length", ValueKind::Number);
static NEXT_HEADER: Field = Field::new("ipv6.nxt", "Next header", ValueKind::Number);
static HOP_LIMIT: Field = Field::new("ipv6.hlim", "Hop limit", ValueKind::Number);
static SOURCE: Field = Field::new("ipv6.src", "Source", ValueKind::Ipv6).also(&["ipv6.addr"]);
static DESTINATION: Field = Field::new("ipv6.dst", "Destination", ValueKind::Ipv6).also(&["ipv6.addr"]);
static FRAGMENT_OFFSET: Field = Field::new("ipv6.fraghdr.offset", "Fragment offset", ValueKind::Number);
static MORE_FRAGMENTS: Field = Field::new("ipv6.fraghdr.more", "More fragments", ValueKind::Flag);
static FRAGMENT_ID: Field = Field::new("ipv6.fraghdr.ident", "Fragment identification", ValueKind::Hex);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "ipv6",
    title: "IPv6",
    claims: &[Claim::EtherType(0x86dd), Claim::IpProtocol(41)],
    fields: &[&VERSION, &TRAFFIC_CLASS, &FLOW, &PAYLOAD_LENGTH, &NEXT_HEADER, &HOP_LIMIT, &SOURCE, &DESTINATION, &FRAGMENT_OFFSET, &MORE_FRAGMENTS, &FRAGMENT_ID],
    dissect,
};

// TODO(NET-3): read the header; until then its bytes are told as data
fn dissect(_: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    Ok(Next::Done)
}
