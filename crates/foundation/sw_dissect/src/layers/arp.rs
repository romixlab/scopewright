//! ARP (RFC 826), of IPv4 addresses over Ethernet.

use crate::{Claim, Dissector, Field, Layer, Next, Stop, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::ARP_PATH;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("arp", ItemType::linked(ITEMS_CRATE, ARP_PATH));

static HARDWARE: Field = Field::new("arp.hw.type", "Hardware type", ValueKind::Number);
static PROTOCOL: Field = Field::new("arp.proto.type", "Protocol type", ValueKind::Hex);
static HARDWARE_SIZE: Field = Field::new("arp.hw.size", "Hardware address size", ValueKind::Number);
static PROTOCOL_SIZE: Field = Field::new("arp.proto.size", "Protocol address size", ValueKind::Number);
static OPERATION: Field = Field::new("arp.opcode", "Operation", ValueKind::Number);
static SENDER_MAC: Field = Field::new("arp.src.hw_mac", "Sender MAC", ValueKind::Mac);
static SENDER_IP: Field = Field::new("arp.src.proto_ipv4", "Sender IP", ValueKind::Ipv4);
static TARGET_MAC: Field = Field::new("arp.dst.hw_mac", "Target MAC", ValueKind::Mac);
static TARGET_IP: Field = Field::new("arp.dst.proto_ipv4", "Target IP", ValueKind::Ipv4);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "arp",
    title: "ARP",
    claims: &[Claim::EtherType(0x0806)],
    fields: &[&HARDWARE, &PROTOCOL, &HARDWARE_SIZE, &PROTOCOL_SIZE, &OPERATION, &SENDER_MAC, &SENDER_IP, &TARGET_MAC, &TARGET_IP],
    dissect,
};

// TODO(NET-3): read the header; until then its bytes are told as data
fn dissect(_: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    Ok(Next::Done)
}
