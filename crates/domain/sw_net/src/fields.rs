//! The fields a filter can name.

use crate::tree::cut;
use sw_dissect::ValueKind;
use sw_net_api::{PACKET_FIELDS_MAX, PacketFieldKind, PacketFieldOwned};
use ww_api::prelude::MaxLen;

/// Every field a filter can name, layer by layer.
///
/// # Panics
///
/// Never: a test holds the fields of the dissectors to [PACKET_FIELDS_MAX].
pub fn fields() -> MaxLen<Vec<PacketFieldOwned>, PACKET_FIELDS_MAX> {
    let all = sw_dissect::fields().map(|field| PacketFieldOwned {
        name: cut(field.name),
        shared: cut(field.aliases.first().copied().unwrap_or_default()),
        label: cut(field.label),
        kind: match field.kind {
            ValueKind::Number | ValueKind::Hex => PacketFieldKind::Number,
            ValueKind::Flag => PacketFieldKind::Flag,
            ValueKind::Mac => PacketFieldKind::Mac,
            ValueKind::Ipv4 => PacketFieldKind::Ipv4,
            ValueKind::Ipv6 => PacketFieldKind::Ipv6,
            ValueKind::Bytes => PacketFieldKind::Bytes,
            ValueKind::Text => PacketFieldKind::Text,
            ValueKind::Group => PacketFieldKind::Group,
        },
    });
    MaxLen::new(all.collect()).expect("a test holds them to PACKET_FIELDS_MAX")
}
