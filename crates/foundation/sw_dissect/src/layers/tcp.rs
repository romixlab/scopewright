//! TCP (RFC 9293).

use crate::{Claim, Dissector, Field, Layer, Next, Segment, Stop, Value, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::{Endpoint, FlowProtocol, StreamNumber, TCP_PATH, Tcp, TcpFlags, TroubleKind};
use ww_si::Bytes;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("tcp", ItemType::linked(ITEMS_CRATE, TCP_PATH));

/// Bytes of a header without options.
const HEADER_MIN: u8 = 20;

static SOURCE_PORT: Field = Field::new("tcp.srcport", "Source port", ValueKind::Number).also(&["tcp.port"]);
static DESTINATION_PORT: Field = Field::new("tcp.dstport", "Destination port", ValueKind::Number).also(&["tcp.port"]);
static SEQUENCE: Field = Field::new("tcp.seq_raw", "Sequence number", ValueKind::Number);
static ACKNOWLEDGEMENT: Field = Field::new("tcp.ack_raw", "Acknowledgement number", ValueKind::Number);
static HEADER_LENGTH: Field = Field::new("tcp.hdr_len", "Header length", ValueKind::Number);
static FLAGS: Field = Field::new("tcp.flags", "Flags", ValueKind::Hex);
static CWR: Field = Field::new("tcp.flags.cwr", "Congestion window reduced", ValueKind::Flag);
static ECE: Field = Field::new("tcp.flags.ece", "ECN echo", ValueKind::Flag);
static URG: Field = Field::new("tcp.flags.urg", "Urgent", ValueKind::Flag);
static ACK: Field = Field::new("tcp.flags.ack", "Acknowledgement", ValueKind::Flag);
static PSH: Field = Field::new("tcp.flags.push", "Push", ValueKind::Flag);
static RST: Field = Field::new("tcp.flags.reset", "Reset", ValueKind::Flag);
static SYN: Field = Field::new("tcp.flags.syn", "Syn", ValueKind::Flag);
static FIN: Field = Field::new("tcp.flags.fin", "Fin", ValueKind::Flag);
static WINDOW: Field = Field::new("tcp.window_size_value", "Window", ValueKind::Number);
static CHECKSUM: Field = Field::new("tcp.checksum", "Checksum", ValueKind::Hex);
static URGENT: Field = Field::new("tcp.urgent_pointer", "Urgent pointer", ValueKind::Number);
static OPTIONS: Field = Field::new("tcp.options", "Options", ValueKind::Bytes);
static DATA_LENGTH: Field = Field::new("tcp.len", "Data length", ValueKind::Number);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "tcp",
    title: "TCP",
    claims: &[Claim::IpProtocol(6)],
    fields: &[
        &SOURCE_PORT,
        &DESTINATION_PORT,
        &SEQUENCE,
        &ACKNOWLEDGEMENT,
        &HEADER_LENGTH,
        &FLAGS,
        &CWR,
        &ECE,
        &URG,
        &ACK,
        &PSH,
        &RST,
        &SYN,
        &FIN,
        &WINDOW,
        &CHECKSUM,
        &URGENT,
        &OPTIONS,
        &DATA_LENGTH,
    ],
    dissect,
};

/// The flags, the highest bit first, as the header holds them.
static FLAG_BITS: [(&Field, TcpFlags); 8] = [
    (&CWR, TcpFlags::CWR),
    (&ECE, TcpFlags::ECE),
    (&URG, TcpFlags::URG),
    (&ACK, TcpFlags::ACK),
    (&PSH, TcpFlags::PSH),
    (&RST, TcpFlags::RST),
    (&SYN, TcpFlags::SYN),
    (&FIN, TcpFlags::FIN),
];

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    let start = layer.at();
    // the header does not say how long the segment is: the layer around it does, whatever the capture kept
    let whole = layer.length_left().get();
    let (mut item, header) = fields(layer)?;
    let data = whole.checked_sub(header.into()).filter(|_| header >= HEADER_MIN);
    if let Some(data) = data {
        // it lies nowhere in the header
        layer.tell(&DATA_LENGTH, 0, Value::Number(data.into()));
        item.length = Bytes::new(data);
    }
    item.stream = stream(layer, &item);
    layer.item("tcp", &item);
    if data.is_none() {
        return Err(layer.stop(TroubleKind::Length, start + 12));
    }
    if header > HEADER_MIN {
        let options = layer.bytes(usize::from(header - HEADER_MIN))?;
        layer.tell(&OPTIONS, options.len(), Value::Bytes(options));
    }
    Ok(Next::Either(Claim::TcpPort(item.destination_port), Claim::TcpPort(item.source_port)))
}

/// The fields before the options, with neither a connection nor data yet, and the length of the header in bytes.
fn fields(layer: &mut Layer<'_, '_>) -> Result<(Tcp, u8), Stop> {
    let source_port = layer.u16(&SOURCE_PORT)?;
    let destination_port = layer.u16(&DESTINATION_PORT)?;
    let sequence = layer.u32(&SEQUENCE)?;
    let acknowledgement = layer.u32(&ACKNOWLEDGEMENT)?;
    let header = header_length(layer)?;
    let flags = flags(layer)?;
    let window = layer.u16(&WINDOW)?;
    // not checked: a network card often writes it after the capture saw the packet
    layer.u16(&CHECKSUM)?;
    layer.u16(&URGENT)?;
    let item = Tcp {
        frame: layer.number(),
        stream: None,
        source_port,
        destination_port,
        sequence,
        acknowledgement,
        flags,
        window,
        length: Bytes::new(0),
    };
    Ok((item, header))
}

/// Tells the segment of `header` to who follows connections, and gives the number of its connection.
fn stream(layer: &mut Layer<'_, '_>, header: &Tcp) -> Option<StreamNumber> {
    let (from, to) = layer.facts().addresses?;
    layer.segment(&Segment {
        protocol: FlowProtocol::Tcp,
        from: Endpoint { address: from, port: header.source_port },
        to: Endpoint { address: to, port: header.destination_port },
        flags: Some(header.flags),
        length: header.length,
    })
}

/// The length of the header in bytes, which the high half of its byte counts in words of 4; the low half is reserved.
fn header_length(layer: &mut Layer<'_, '_>) -> Result<u8, Stop> {
    let [byte] = layer.take()?;
    let header = (byte >> 4) * 4;
    layer.tell(&HEADER_LENGTH, 1, Value::Number(header.into()));
    Ok(header)
}

/// The flags, told as the number a filter compares, which is the head of the group of each.
fn flags(layer: &mut Layer<'_, '_>) -> Result<TcpFlags, Stop> {
    let [byte] = layer.take()?;
    let flags = TcpFlags(byte);
    layer.group(&FLAGS, 1, Value::Number(byte.into()));
    for (field, flag) in FLAG_BITS {
        layer.tell(field, 1, Value::Flag(flags.has(flag)));
    }
    layer.end_group();
    Ok(flags)
}
