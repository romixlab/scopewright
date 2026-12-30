//! ICMP of IPv4 (RFC 792).

use crate::{Claim, Dissector, Field, Layer, Next, Stop, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::ICMP_PATH;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("icmp", ItemType::linked(ITEMS_CRATE, ICMP_PATH));

static MESSAGE_TYPE: Field = Field::new("icmp.type", "Type", ValueKind::Number);
static CODE: Field = Field::new("icmp.code", "Code", ValueKind::Number);
static CHECKSUM: Field = Field::new("icmp.checksum", "Checksum", ValueKind::Hex);
static ID: Field = Field::new("icmp.ident", "Identifier", ValueKind::Number);
static SEQUENCE: Field = Field::new("icmp.seq", "Sequence number", ValueKind::Number);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "icmp",
    title: "ICMP",
    claims: &[Claim::IpProtocol(1)],
    fields: &[&MESSAGE_TYPE, &CODE, &CHECKSUM, &ID, &SEQUENCE],
    dissect,
};

// TODO(NET-3): read the header; until then its bytes are told as data
fn dissect(_: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    Ok(Next::Done)
}
