//! UDP (RFC 768).

use crate::{Claim, Dissector, Field, Layer, Next, Segment, Stop, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::{Endpoint, FlowProtocol, TroubleKind, UDP_PATH, Udp};
use ww_si::Bytes;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("udp", ItemType::linked(ITEMS_CRATE, UDP_PATH));

/// Bytes of a header.
const HEADER: u16 = 8;

static SOURCE_PORT: Field = Field::new("udp.srcport", "Source port", ValueKind::Number).also(&["udp.port"]);
static DESTINATION_PORT: Field = Field::new("udp.dstport", "Destination port", ValueKind::Number).also(&["udp.port"]);
static LENGTH: Field = Field::new("udp.length", "Length", ValueKind::Number);
static CHECKSUM: Field = Field::new("udp.checksum", "Checksum", ValueKind::Hex);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "udp",
    title: "UDP",
    claims: &[Claim::IpProtocol(17)],
    fields: &[&SOURCE_PORT, &DESTINATION_PORT, &LENGTH, &CHECKSUM],
    dissect,
};

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    let start = layer.at();
    let source_port = layer.u16(&SOURCE_PORT)?;
    let destination_port = layer.u16(&DESTINATION_PORT)?;
    let length = layer.u16(&LENGTH)?;
    // not checked: a network card often writes it after the capture saw the packet
    layer.u16(&CHECKSUM)?;
    let addresses = layer.facts().addresses;
    // a 0 is a datagram longer than the field counts (RFC 2675), or one the network card is to cut
    let data = if length == 0 { layer.rest().len() as u32 } else { u32::from(length.saturating_sub(HEADER)) };
    let stream = addresses.and_then(|(from, to)| {
        layer.segment(&Segment {
            protocol: FlowProtocol::Udp,
            from: Endpoint { address: from, port: source_port },
            to: Endpoint { address: to, port: destination_port },
            flags: None,
            length: Bytes::new(data),
        })
    });
    let item = Udp { frame: layer.number(), stream, source_port, destination_port, length: Bytes::new(length) };
    layer.item("udp", &item);
    if length != 0 {
        if length < HEADER {
            return Err(layer.stop(TroubleKind::Length, start + 4));
        }
        layer.limit(start, length.into());
    }
    Ok(Next::Either(Claim::UdpPort(destination_port), Claim::UdpPort(source_port)))
}
