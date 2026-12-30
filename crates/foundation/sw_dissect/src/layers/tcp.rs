//! TCP (RFC 9293).

use crate::{Claim, Dissector, Field, Layer, Next, Stop, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::TCP_PATH;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("tcp", ItemType::linked(ITEMS_CRATE, TCP_PATH));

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
    fields: &[&SOURCE_PORT, &DESTINATION_PORT, &SEQUENCE, &ACKNOWLEDGEMENT, &HEADER_LENGTH, &FLAGS, &CWR, &ECE, &URG, &ACK, &PSH, &RST, &SYN, &FIN, &WINDOW, &CHECKSUM, &URGENT, &OPTIONS, &DATA_LENGTH],
    dissect,
};

// TODO(NET-3): read the header; until then its bytes are told as data
fn dissect(_: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    Ok(Next::Done)
}
