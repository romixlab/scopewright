//! The fields a filter can name.

use crate::tree::cut;
use sw_dissect::{Field, ValueKind};
use sw_net_api::{PACKET_FIELDS_MAX, PacketFieldKind, PacketFieldOwned};
use ww_api::prelude::MaxLen;

/// The number of the TCP connection a packet is of, which the decoder's headers tell and no dissector.
pub(crate) static TCP_STREAM: Field = Field::new("tcp.stream", "Connection number", ValueKind::Number);
/// The same of UDP.
pub(crate) static UDP_STREAM: Field = Field::new("udp.stream", "Connection number", ValueKind::Number);

/// Every field a filter can name: those the dissectors tell, layer by layer, and the numbers of the connections.
pub(crate) fn all() -> impl Iterator<Item = &'static Field> {
    sw_dissect::fields().chain([&TCP_STREAM, &UDP_STREAM])
}

/// Every field a filter can name, layer by layer.
///
/// # Panics
///
/// Never: a test holds the fields of the dissectors to [PACKET_FIELDS_MAX].
pub fn fields() -> MaxLen<Vec<PacketFieldOwned>, PACKET_FIELDS_MAX> {
    let all = all().map(|field| PacketFieldOwned {
        name: cut(field.name),
        shared: cut(field.aliases.first().copied().unwrap_or_default()),
        label: cut(field.label),
        kind: match field.kind {
            ValueKind::Number | ValueKind::Hex | ValueKind::Signed => PacketFieldKind::Number,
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
