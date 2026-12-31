//! IPv4 (RFC 791).

use crate::{Checksum, Claim, Dissector, Field, Layer, Next, Stop, Value, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::{IPV4_PATH, IpAddress, Ipv4, TroubleKind};
use ww_si::Bytes;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("ipv4", ItemType::linked(ITEMS_CRATE, IPV4_PATH));

/// Bytes of a header without options.
const HEADER_MIN: usize = 20;

static VERSION: Field = Field::new("ip.version", "Version", ValueKind::Number);
static HEADER_LENGTH: Field = Field::new("ip.hdr_len", "Header length", ValueKind::Number);
static SERVICES: Field = Field::new("ip.dsfield", "Differentiated services", ValueKind::Hex);
static LENGTH: Field = Field::new("ip.len", "Total length", ValueKind::Number);
static ID: Field = Field::new("ip.id", "Identification", ValueKind::Hex);
static FLAGS: Field = Field::new("ip.flags", "Flags", ValueKind::Group);
static DONT_FRAGMENT: Field = Field::new("ip.flags.df", "Don't fragment", ValueKind::Flag);
static MORE_FRAGMENTS: Field = Field::new("ip.flags.mf", "More fragments", ValueKind::Flag);
static FRAGMENT_OFFSET: Field = Field::new("ip.frag_offset", "Fragment offset", ValueKind::Number);
static TTL: Field = Field::new("ip.ttl", "Time to live", ValueKind::Number);
static PROTOCOL: Field = Field::new("ip.proto", "Protocol", ValueKind::Number);
static CHECKSUM: Field = Field::new("ip.checksum", "Header checksum", ValueKind::Hex);
static SOURCE: Field = Field::new("ip.src", "Source", ValueKind::Ipv4).also(&["ip.addr"]);
static DESTINATION: Field = Field::new("ip.dst", "Destination", ValueKind::Ipv4).also(&["ip.addr"]);
static OPTIONS: Field = Field::new("ip.options", "Options", ValueKind::Bytes);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "ip",
    title: "IPv4",
    // protocol 4: a packet of IPv4 within another of either version
    claims: &[Claim::EtherType(0x0800), Claim::IpProtocol(4)],
    fields: &[
        &VERSION,
        &HEADER_LENGTH,
        &SERVICES,
        &LENGTH,
        &ID,
        &FLAGS,
        &DONT_FRAGMENT,
        &MORE_FRAGMENTS,
        &FRAGMENT_OFFSET,
        &TTL,
        &PROTOCOL,
        &CHECKSUM,
        &SOURCE,
        &DESTINATION,
        &OPTIONS,
    ],
    dissect,
};

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    let start = layer.at();
    let whole = layer.rest();
    let header = header_length(layer)?;
    let (item, checksum) = fields(layer)?;
    layer.item("ipv4", &item);
    layer.facts().addresses = Some((IpAddress::V4(item.source), IpAddress::V4(item.destination)));
    if header > HEADER_MIN {
        let options = layer.bytes(header - HEADER_MIN)?;
        layer.tell(&OPTIONS, options.len(), Value::Bytes(options));
    }
    // a 0 is no checksum: the network card was to write it after the capture
    if checksum != 0 && !holds(whole.get(..header).unwrap_or_default()) {
        layer.trouble(TroubleKind::Checksum, start + 10);
    }
    let length = item.length.get();
    // a 0 is the same card's work: it cuts the segment into packets and writes each length
    if length != 0 {
        if usize::from(length) < header {
            return Err(layer.stop(TroubleKind::Length, start + 2));
        }
        layer.limit(start, length.into());
    }
    // the headers of what a packet carries are in its first fragment alone
    let is_first = item.fragment_offset.get() == 0;
    Ok(if is_first { Next::Carries(Claim::IpProtocol(item.protocol)) } else { Next::Done })
}

/// The fields after the first byte and before the options, and the checksum.
fn fields(layer: &mut Layer<'_, '_>) -> Result<(Ipv4, u16), Stop> {
    layer.u8(&SERVICES)?;
    let length = Bytes::new(layer.u16(&LENGTH)?);
    let id = layer.u16(&ID)?;
    let (dont_fragment, more_fragments, fragment_offset) = fragment(layer)?;
    let ttl = layer.u8(&TTL)?;
    let protocol = layer.u8(&PROTOCOL)?;
    let checksum = layer.u16(&CHECKSUM)?;
    let source = layer.ipv4(&SOURCE)?;
    let destination = layer.ipv4(&DESTINATION)?;
    let item = Ipv4 {
        frame: layer.number(),
        source,
        destination,
        protocol,
        ttl,
        length,
        id,
        dont_fragment,
        more_fragments,
        fragment_offset: Bytes::new(fragment_offset),
    };
    Ok((item, checksum))
}

/// Whether the checksum in `header` is right.
fn holds(header: &[u8]) -> bool {
    let mut sum = Checksum::default();
    sum.add(header);
    sum.holds()
}

/// The version and the length of the header in bytes.
fn header_length(layer: &mut Layer<'_, '_>) -> Result<usize, Stop> {
    let start = layer.at();
    let [first] = layer.take()?;
    layer.tell(&VERSION, 1, Value::Number((first >> 4).into()));
    let header = usize::from(first & 0xf) * 4;
    layer.tell(&HEADER_LENGTH, 1, Value::Number(header as u64));
    if first >> 4 != 4 {
        return Err(layer.stop(TroubleKind::Value, start));
    }
    if header < HEADER_MIN {
        return Err(layer.stop(TroubleKind::Length, start));
    }
    Ok(header)
}

/// What the packet says of its fragments: whether it must stay whole, whether more follow, and where this one begins in
/// bytes.
fn fragment(layer: &mut Layer<'_, '_>) -> Result<(bool, bool, u16), Stop> {
    let word = u16::from_be_bytes(layer.take()?);
    let (dont_fragment, more_fragments) = (word & 0x4000 != 0, word & 0x2000 != 0);
    let offset = (word & 0x1fff) << 3;
    layer.group(&FLAGS, 2, Value::Group);
    layer.tell(&DONT_FRAGMENT, 2, Value::Flag(dont_fragment));
    layer.tell(&MORE_FRAGMENTS, 2, Value::Flag(more_fragments));
    layer.end_group();
    layer.tell(&FRAGMENT_OFFSET, 2, Value::Number(offset.into()));
    Ok((dont_fragment, more_fragments, offset))
}
