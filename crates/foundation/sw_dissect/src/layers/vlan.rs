//! A VLAN tag (IEEE 802.1Q, clause 9).

use crate::{Claim, Dissector, Field, Layer, Next, Stop, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::VLAN_PATH;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("vlan", ItemType::linked(ITEMS_CRATE, VLAN_PATH));

static PRIORITY: Field = Field::new("vlan.priority", "Priority", ValueKind::Number);
static DROP_ELIGIBLE: Field = Field::new("vlan.dei", "Drop eligible", ValueKind::Flag);
static ID: Field = Field::new("vlan.id", "VLAN", ValueKind::Number);
static ETHER_TYPE: Field = Field::new("vlan.etype", "Type", ValueKind::Hex);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "vlan",
    title: "VLAN tag",
    claims: &[Claim::EtherType(0x8100), Claim::EtherType(0x88a8)],
    fields: &[&PRIORITY, &DROP_ELIGIBLE, &ID, &ETHER_TYPE],
    dissect,
};

// TODO(NET-3): read the header; until then its bytes are told as data
fn dissect(_: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    Ok(Next::Done)
}
