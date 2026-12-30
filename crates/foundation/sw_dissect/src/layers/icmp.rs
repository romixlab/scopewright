//! ICMP of IPv4 (RFC 792).

use crate::{Claim, Dissector, Field, Layer, Next, Stop, ValueKind};
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::{ICMP_PATH, Icmp, IcmpEcho, IpVersion};

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("icmp", ItemType::linked(ITEMS_CRATE, ICMP_PATH));

static MESSAGE_TYPE: Field = Field::new("icmp.type", "Type", ValueKind::Number);
static CODE: Field = Field::new("icmp.code", "Code", ValueKind::Number);
static CHECKSUM: Field = Field::new("icmp.checksum", "Checksum", ValueKind::Hex);
static ID: Field = Field::new("icmp.ident", "Identifier", ValueKind::Number);
static SEQUENCE: Field = Field::new("icmp.seq", "Sequence number", ValueKind::Number);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "icmp",
    title: "ICMP",
    claims: &[Claim::IpProtocol(1)],
    fields: &[&MESSAGE_TYPE, &CODE, &CHECKSUM, &ID, &SEQUENCE],
    dissect,
};

/// An echo reply and an echo.
static MESSAGE: Message = Message {
    version: IpVersion::V4,
    echoes: [0, 8],
    message_type: &MESSAGE_TYPE,
    code: &CODE,
    checksum: &CHECKSUM,
    id: &ID,
    sequence: &SEQUENCE,
};

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    MESSAGE.read(layer)
}

/// In what the messages of the two versions of IP differ: they are laid out alike.
pub(super) struct Message {
    pub(super) version: IpVersion,
    /// The types that have an identifier and a sequence number.
    pub(super) echoes: [u8; 2],
    pub(super) message_type: &'static Field,
    pub(super) code: &'static Field,
    pub(super) checksum: &'static Field,
    pub(super) id: &'static Field,
    pub(super) sequence: &'static Field,
}

impl Message {
    /// Reads one. What follows its header is data: the packet that an error quotes is no traffic of its own.
    pub(super) fn read(&self, layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
        let message_type = layer.u8(self.message_type)?;
        let code = layer.u8(self.code)?;
        layer.u16(self.checksum)?;
        let echo = if self.echoes.contains(&message_type) {
            Some(IcmpEcho { id: layer.u16(self.id)?, sequence: layer.u16(self.sequence)? })
        } else {
            None
        };
        let item = Icmp {
            frame: layer.number(),
            version: self.version,
            message_type,
            code,
            echo,
        };
        layer.item("icmp", &item);
        Ok(Next::Done)
    }
}
