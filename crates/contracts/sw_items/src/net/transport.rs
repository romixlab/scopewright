//! The headers of TCP (RFC 9293) and UDP (RFC 768).

use super::{FrameNumber, StreamNumber};
use ww_api::prelude::*;
use ww_si::Bytes;

/// The path of a TCP header's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const TCP_PATH: &str = "net::Tcp";
/// The path of a UDP header's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const UDP_PATH: &str = "net::Udp";

/// The flags of a TCP segment, as the low 8 bits of its header hold them: `tcp.flags`.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct TcpFlags(pub u8);

impl TcpFlags {
    /// The sender sends no more.
    pub const FIN: Self = Self(0x01);
    /// The sender opens the connection.
    pub const SYN: Self = Self(0x02);
    /// The connection is broken off.
    pub const RST: Self = Self(0x04);
    /// The data goes to the program at once.
    pub const PSH: Self = Self(0x08);
    /// The acknowledgement number counts.
    pub const ACK: Self = Self(0x10);
    /// The urgent pointer counts.
    pub const URG: Self = Self(0x20);
    /// The receiver heard of congestion.
    pub const ECE: Self = Self(0x40);
    /// The sender slowed down.
    pub const CWR: Self = Self(0x80);

    /// Whether every flag of `other` is set.
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl core::fmt::Display for TcpFlags {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let names = [
            (Self::SYN, "SYN"),
            (Self::FIN, "FIN"),
            (Self::RST, "RST"),
            (Self::PSH, "PSH"),
            (Self::ACK, "ACK"),
            (Self::URG, "URG"),
            (Self::ECE, "ECE"),
            (Self::CWR, "CWR"),
        ];
        let mut gap = "";
        for (_, name) in names.iter().filter(|(flag, _)| self.has(*flag)) {
            write!(f, "{gap}{name}")?;
            gap = ", ";
        }
        if gap.is_empty() { f.write_str("none") } else { Ok(()) }
    }
}

/// The header of a TCP segment.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Tcp {
    /// The frame it is in.
    pub frame: FrameNumber,
    /// The connection it belongs to; none for one past the most the decoder follows.
    pub stream: Option<StreamNumber>,
    /// The port of who sent it.
    pub source_port: u16,
    /// The port of whom it is for.
    pub destination_port: u16,
    /// The number of its first byte of data, as on the wire.
    pub sequence: u32,
    /// The next byte its sender waits for, as on the wire; it counts with [TcpFlags::ACK].
    pub acknowledgement: u32,
    /// Its flags.
    pub flags: TcpFlags,
    /// The window as on the wire, not scaled.
    pub window: u16,
    /// Its data, without the header.
    pub length: Bytes<u32>,
}

/// The header of a UDP datagram.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Udp {
    /// The frame it is in.
    pub frame: FrameNumber,
    /// The connection it belongs to; none for one past the most the decoder follows.
    pub stream: Option<StreamNumber>,
    /// The port of who sent it.
    pub source_port: u16,
    /// The port of whom it is for.
    pub destination_port: u16,
    /// How long it says it is, its header of 8 bytes included.
    pub length: Bytes<u16>,
}
