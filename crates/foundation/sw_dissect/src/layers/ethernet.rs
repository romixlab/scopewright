//! Ethernet (IEEE 802.3, clause 3).

use crate::{Claim, Dissector, Field, Layer, Next, Stop, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::{ETHERNET_PATH, Ethernet, LinkType};

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("ethernet", ItemType::linked(ITEMS_CRATE, ETHERNET_PATH));

/// A number below this in the place of the EtherType is the length of the frame's data.
const TYPES_FROM: u16 = 0x0600;

static DESTINATION: Field = Field::new("eth.dst", "Destination", ValueKind::Mac).also(&["eth.addr"]);
static SOURCE: Field = Field::new("eth.src", "Source", ValueKind::Mac).also(&["eth.addr"]);
static ETHER_TYPE: Field = Field::new("eth.type", "Type", ValueKind::Hex);
static LENGTH: Field = Field::new("eth.len", "Length", ValueKind::Number);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "eth",
    title: "Ethernet",
    claims: &[Claim::Link(LinkType::ETHERNET)],
    fields: &[&DESTINATION, &SOURCE, &ETHER_TYPE, &LENGTH],
    dissect,
};

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    let destination = layer.mac(&DESTINATION)?;
    let source = layer.mac(&SOURCE)?;
    let number = u16::from_be_bytes(layer.take()?);
    let is_type = number >= TYPES_FROM;
    layer.tell(if is_type { &ETHER_TYPE } else { &LENGTH }, 2, crate::Value::Number(number.into()));
    let ether_type = is_type.then_some(number);
    layer.item("ethernet", &Ethernet { frame: layer.number(), destination, source, ether_type });
    if !is_type {
        layer.limit(layer.at(), number.into());
    }
    Ok(ether_type.map_or(Next::Done, |number| Next::Carries(Claim::EtherType(number))))
}
