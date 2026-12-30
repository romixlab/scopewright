//! A VLAN tag (IEEE 802.1Q, clause 9).

use crate::{Claim, Dissector, Field, Layer, Next, Stop, Value, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::{VLAN_PATH, Vlan};

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("vlan", ItemType::linked(ITEMS_CRATE, VLAN_PATH));

/// A number below this in the place of the EtherType is the length of the frame's data (IEEE 802.3, clause 3.2.6).
const TYPES_FROM: u16 = 0x0600;

static PRIORITY: Field = Field::new("vlan.priority", "Priority", ValueKind::Number);
static DROP_ELIGIBLE: Field = Field::new("vlan.dei", "Drop eligible", ValueKind::Flag);
static ID: Field = Field::new("vlan.id", "VLAN", ValueKind::Number);
static ETHER_TYPE: Field = Field::new("vlan.etype", "Type", ValueKind::Hex);
static LENGTH: Field = Field::new("vlan.len", "Length", ValueKind::Number);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "vlan",
    title: "VLAN tag",
    claims: &[Claim::EtherType(0x8100), Claim::EtherType(0x88a8)],
    fields: &[&PRIORITY, &DROP_ELIGIBLE, &ID, &ETHER_TYPE, &LENGTH],
    dissect,
};

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    // 3 bits of priority, 1 of drop eligible, 12 of the VLAN
    let control = u16::from_be_bytes(layer.take()?);
    let [high, _] = control.to_be_bytes();
    let priority = high >> 5;
    let drop_eligible = control & 0x1000 != 0;
    let id = control & 0x0fff;
    layer.tell(&PRIORITY, 2, Value::Number(priority.into()));
    layer.tell(&DROP_ELIGIBLE, 2, Value::Flag(drop_eligible));
    layer.tell(&ID, 2, Value::Number(id.into()));
    let ether_type = u16::from_be_bytes(layer.take()?);
    let is_type = ether_type >= TYPES_FROM;
    layer.tell(if is_type { &ETHER_TYPE } else { &LENGTH }, 2, Value::Number(ether_type.into()));
    layer.item("vlan", &Vlan { frame: layer.number(), id, priority, drop_eligible, ether_type });
    if is_type {
        return Ok(Next::Carries(Claim::EtherType(ether_type)));
    }
    layer.limit(layer.at(), ether_type.into());
    Ok(Next::Done)
}
