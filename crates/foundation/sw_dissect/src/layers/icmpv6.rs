//! ICMP of IPv6 (RFC 4443); its items go to the track of [super::icmp].

use super::icmp::Message;
use crate::{Claim, Dissector, Field, Layer, Next, Stop, ValueKind};
use sw_items::net::IpVersion;

static MESSAGE_TYPE: Field = Field::new("icmpv6.type", "Type", ValueKind::Number);
static CODE: Field = Field::new("icmpv6.code", "Code", ValueKind::Number);
static CHECKSUM: Field = Field::new("icmpv6.checksum", "Checksum", ValueKind::Hex);
static ID: Field = Field::new("icmpv6.echo.identifier", "Identifier", ValueKind::Number);
static SEQUENCE: Field = Field::new("icmpv6.echo.sequence_number", "Sequence number", ValueKind::Number);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "icmpv6",
    title: "ICMPv6",
    claims: &[Claim::IpProtocol(58)],
    fields: &[&MESSAGE_TYPE, &CODE, &CHECKSUM, &ID, &SEQUENCE],
    dissect,
};

/// An echo request and an echo reply.
static MESSAGE: Message = Message {
    version: IpVersion::V6,
    echoes: [128, 129],
    message_type: &MESSAGE_TYPE,
    code: &CODE,
    checksum: &CHECKSUM,
    id: &ID,
    sequence: &SEQUENCE,
};

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    MESSAGE.read(layer)
}
