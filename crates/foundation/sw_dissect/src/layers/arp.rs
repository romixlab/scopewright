//! ARP (RFC 826), of IPv4 addresses over Ethernet.

use crate::{Claim, Dissector, Field, Layer, Next, Stop, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::{ARP_PATH, Arp};

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("arp", ItemType::linked(ITEMS_CRATE, ARP_PATH));

/// The hardware type, protocol type and address sizes of IPv4 over Ethernet.
const IPV4_OVER_ETHERNET: (u16, u16, u8, u8) = (1, 0x0800, 6, 4);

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
    fields: &[
        &HARDWARE,
        &PROTOCOL,
        &HARDWARE_SIZE,
        &PROTOCOL_SIZE,
        &OPERATION,
        &SENDER_MAC,
        &SENDER_IP,
        &TARGET_MAC,
        &TARGET_IP,
    ],
    dissect,
};

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    let hardware = layer.u16(&HARDWARE)?;
    let protocol = layer.u16(&PROTOCOL)?;
    let hardware_size = layer.u8(&HARDWARE_SIZE)?;
    let protocol_size = layer.u8(&PROTOCOL_SIZE)?;
    let operation = layer.u16(&OPERATION)?;
    if (hardware, protocol, hardware_size, protocol_size) == IPV4_OVER_ETHERNET {
        addresses(layer, operation)?;
    } else {
        skip_addresses(layer, hardware_size, protocol_size)?;
    }
    // a packet says no length: it ends with its addresses, and the padding of a short frame follows
    layer.limit(layer.at(), 0);
    Ok(Next::Done)
}

/// Reads the addresses of IPv4 over Ethernet, and tells the packet that does `operation` as an item.
fn addresses(layer: &mut Layer<'_, '_>, operation: u16) -> Result<(), Stop> {
    let sender_mac = layer.mac(&SENDER_MAC)?;
    let sender_ip = layer.ipv4(&SENDER_IP)?;
    let target_mac = layer.mac(&TARGET_MAC)?;
    let target_ip = layer.ipv4(&TARGET_IP)?;
    let frame = layer.number();
    layer.item("arp", &Arp { frame, operation, sender_mac, sender_ip, target_mac, target_ip });
    Ok(())
}

/// Skips the addresses of the sender, then those of the target, of a kind no field holds.
fn skip_addresses(layer: &mut Layer<'_, '_>, hardware_size: u8, protocol_size: u8) -> Result<(), Stop> {
    for size in [hardware_size, protocol_size, hardware_size, protocol_size] {
        layer.bytes(size.into())?;
    }
    Ok(())
}
