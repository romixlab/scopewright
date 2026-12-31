//! IPv6 with its extension headers (RFC 8200).

use crate::{Claim, Dissector, Field, Layer, Next, Stop, Value, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::{IPV6_PATH, IpAddress, Ipv6, TroubleKind};
use ww_si::Bytes;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("ipv6", ItemType::linked(ITEMS_CRATE, IPV6_PATH));

/// Bytes of the header without extensions.
const HEADER: usize = 40;
/// Most headers looked at after the fixed one to find the protocol: each extension once, the destination options twice,
/// and the protocol itself.
const CHAIN_MAX: usize = 8;

/// The numbers of the extension headers walked here.
const HOP_BY_HOP: u8 = 0;
const ROUTING: u8 = 43;
const FRAGMENT: u8 = 44;
const AUTHENTICATION: u8 = 51;
const DESTINATION_OPTIONS: u8 = 60;
/// The number that says nothing follows.
const NO_NEXT_HEADER: u8 = 59;

static VERSION: Field = Field::new("ipv6.version", "Version", ValueKind::Number);
static TRAFFIC_CLASS: Field = Field::new("ipv6.tclass", "Traffic class", ValueKind::Hex);
static FLOW: Field = Field::new("ipv6.flow", "Flow label", ValueKind::Hex);
static PAYLOAD_LENGTH: Field = Field::new("ipv6.plen", "Payload length", ValueKind::Number);
static NEXT_HEADER: Field = Field::new("ipv6.nxt", "Next header", ValueKind::Number);
static HOP_LIMIT: Field = Field::new("ipv6.hlim", "Hop limit", ValueKind::Number);
static SOURCE: Field = Field::new("ipv6.src", "Source", ValueKind::Ipv6).also(&["ipv6.addr"]);
static DESTINATION: Field = Field::new("ipv6.dst", "Destination", ValueKind::Ipv6).also(&["ipv6.addr"]);
static HOP_BY_HOP_HEADER: Field = Field::new("ipv6.hopopts", "Hop-by-hop options", ValueKind::Bytes);
static ROUTING_HEADER: Field = Field::new("ipv6.routing", "Routing header", ValueKind::Bytes);
static DESTINATION_HEADER: Field = Field::new("ipv6.dstopts", "Destination options", ValueKind::Bytes);
static FRAGMENT_OFFSET: Field = Field::new("ipv6.fraghdr.offset", "Fragment offset", ValueKind::Number);
static MORE_FRAGMENTS: Field = Field::new("ipv6.fraghdr.more", "More fragments", ValueKind::Flag);
static FRAGMENT_ID: Field = Field::new("ipv6.fraghdr.ident", "Fragment identification", ValueKind::Hex);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "ipv6",
    title: "IPv6",
    claims: &[Claim::EtherType(0x86dd), Claim::IpProtocol(41)],
    fields: &[
        &VERSION,
        &TRAFFIC_CLASS,
        &FLOW,
        &PAYLOAD_LENGTH,
        &NEXT_HEADER,
        &HOP_LIMIT,
        &SOURCE,
        &DESTINATION,
        &HOP_BY_HOP_HEADER,
        &ROUTING_HEADER,
        &DESTINATION_HEADER,
        &FRAGMENT_OFFSET,
        &MORE_FRAGMENTS,
        &FRAGMENT_ID,
    ],
    dissect,
};

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    let start = layer.at();
    let (mut item, first) = fixed(layer)?;
    layer.facts().addresses = Some((IpAddress::V6(item.source), IpAddress::V6(item.destination)));
    let length = item.payload_length.get();
    // a 0 is a jumbogram (RFC 2675), whose length does not fit the field, or a packet left for the network card to cut:
    // every header but the one that says nothing follows takes bytes
    if length != 0 || first == NO_NEXT_HEADER {
        layer.limit(start, HEADER + usize::from(length));
    }
    let next = extensions(layer, first, &mut item);
    // told after the extensions, which name its protocol; where they do not read, it has none
    layer.item("ipv6", &item);
    next
}

/// The fixed header, as an item without what the extensions say, and the number of the header after it.
fn fixed(layer: &mut Layer<'_, '_>) -> Result<(Ipv6, u8), Stop> {
    let flow_label = first_word(layer)?;
    let payload_length = Bytes::new(layer.u16(&PAYLOAD_LENGTH)?);
    let next = layer.u8(&NEXT_HEADER)?;
    let hop_limit = layer.u8(&HOP_LIMIT)?;
    let source = layer.ipv6(&SOURCE)?;
    let destination = layer.ipv6(&DESTINATION)?;
    let item = Ipv6 {
        frame: layer.number(),
        source,
        destination,
        protocol: None,
        hop_limit,
        payload_length,
        flow_label,
        fragment_offset: None,
    };
    Ok((item, next))
}

/// The version, the traffic class and the flow label, which is given.
fn first_word(layer: &mut Layer<'_, '_>) -> Result<u32, Stop> {
    let start = layer.at();
    let [first] = layer.take()?;
    layer.tell(&VERSION, 1, Value::Number((first >> 4).into()));
    if first >> 4 != 6 {
        return Err(layer.stop(TroubleKind::Value, start));
    }
    let [second] = layer.take()?;
    let class = (first & 0xf) << 4 | second >> 4;
    layer.tell(&TRAFFIC_CLASS, 2, Value::Number(class.into()));
    let [third, fourth] = layer.take()?;
    let flow = u32::from_be_bytes([0, second & 0xf, third, fourth]);
    layer.tell(&FLOW, 3, Value::Number(flow.into()));
    Ok(flow)
}

/// Walks the extension headers from the one of number `first` on, writes what they say into `item`, and gives what
/// follows them.
fn extensions(layer: &mut Layer<'_, '_>, first: u8, item: &mut Ipv6) -> Result<Next, Stop> {
    let mut next = first;
    for nth in 0..CHAIN_MAX {
        if !is_extension(next) {
            item.protocol = Some(next);
            return Ok(carries(next));
        }
        // hop-by-hop options stand right after the fixed header or not at all
        if next == HOP_BY_HOP && nth > 0 {
            layer.trouble(TroubleKind::Value, layer.at());
        }
        next = extension(layer, next, item)?;
        // the headers of what a packet carries are in its first fragment alone
        if item.fragment_offset.is_some_and(|offset| offset.get() > 0) {
            item.protocol = Some(next).filter(|number| !is_extension(*number));
            return Ok(Next::Done);
        }
    }
    Err(layer.stop(TroubleKind::Deep, layer.at()))
}

/// The extension header of number `number`, whose fragment offset goes into `item`; gives the number of the next.
fn extension(layer: &mut Layer<'_, '_>, number: u8, item: &mut Ipv6) -> Result<u8, Stop> {
    match number {
        HOP_BY_HOP => counted(layer, &HOP_BY_HOP_HEADER),
        ROUTING => counted(layer, &ROUTING_HEADER),
        AUTHENTICATION => authentication(layer),
        FRAGMENT => {
            let (next, offset) = fragment(layer)?;
            item.fragment_offset = Some(Bytes::new(offset));
            Ok(next)
        }
        _ => counted(layer, &DESTINATION_HEADER),
    }
}

/// What follows the last header, which names `protocol`.
fn carries(protocol: u8) -> Next {
    if protocol == NO_NEXT_HEADER {
        Next::Done
    } else {
        Next::Carries(Claim::IpProtocol(protocol))
    }
}

/// Whether `number` is that of an extension header, which names the protocol only further on.
fn is_extension(number: u8) -> bool {
    matches!(number, HOP_BY_HOP | ROUTING | FRAGMENT | AUTHENTICATION | DESTINATION_OPTIONS)
}

/// The options or the routing header, which count their length in 8 bytes beyond the first 8, told whole as `field`;
/// gives the number of the next.
fn counted(layer: &mut Layer<'_, '_>, field: &'static Field) -> Result<u8, Stop> {
    let whole = layer.rest();
    let [next, units] = layer.take()?;
    let length = (usize::from(units) + 1) * 8;
    layer.bytes(length - 2)?;
    layer.tell(field, length, Value::Bytes(whole.get(..length).unwrap_or_default()));
    Ok(next)
}

/// The authentication header (RFC 4302), which counts its length in 4 bytes less 2; gives the number of the next.
fn authentication(layer: &mut Layer<'_, '_>) -> Result<u8, Stop> {
    let start = layer.at();
    let [next, units] = layer.take()?;
    // its fixed fields alone take 12 bytes
    if units == 0 {
        return Err(layer.stop(TroubleKind::Length, start + 1));
    }
    layer.bytes((usize::from(units) + 2) * 4 - 2)?;
    Ok(next)
}

/// The fragment header, always of 8 bytes: the number of the next, and where the fragment begins in bytes.
fn fragment(layer: &mut Layer<'_, '_>) -> Result<(u8, u16), Stop> {
    let [next, _reserved] = layer.take()?;
    let word = u16::from_be_bytes(layer.take()?);
    // the upper 13 bits count 8 bytes each: with the lower 3 cleared, the word is the offset in bytes
    let offset = word & 0xfff8;
    layer.tell(&FRAGMENT_OFFSET, 2, Value::Number(offset.into()));
    layer.tell(&MORE_FRAGMENTS, 2, Value::Flag(word & 1 != 0));
    layer.u32(&FRAGMENT_ID)?;
    Ok((next, offset))
}
