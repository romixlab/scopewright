//! The headers of IPv4 (RFC 791) and IPv6 (RFC 8200).

use super::{FrameNumber, Ipv4Address, Ipv6Address};
use ww_api::prelude::*;
use ww_si::Bytes;

/// The path of an IPv4 header's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const IPV4_PATH: &str = "net::Ipv4";
/// The path of an IPv6 header's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const IPV6_PATH: &str = "net::Ipv6";

/// The header of an IPv4 packet.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Ipv4 {
    /// The frame it is in.
    pub frame: FrameNumber,
    /// Who sent it.
    pub source: Ipv4Address,
    /// Whom it is for.
    pub destination: Ipv4Address,
    /// What it carries, by the number of the protocol.
    pub protocol: u8,
    /// The routers it may still pass.
    // spirit-level: allow(exact-units-quantity) a count of routers, no time: RFC 791 names the field so
    pub ttl: u8,
    /// How long it says it is, header included.
    pub length: Bytes<u16>,
    /// The number its fragments share.
    pub id: u16,
    /// Whether it must not be cut into fragments.
    pub dont_fragment: bool,
    /// Whether more fragments follow it.
    pub more_fragments: bool,
    /// Where this fragment begins in the whole packet; 0 for a packet that is whole.
    pub fragment_offset: Bytes<u16>,
}

/// The header of an IPv6 packet.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Ipv6 {
    /// The frame it is in.
    pub frame: FrameNumber,
    /// Who sent it.
    pub source: Ipv6Address,
    /// Whom it is for.
    pub destination: Ipv6Address,
    /// What it carries after its extension headers, by the number of the protocol; none where they do not read.
    pub protocol: Option<u8>,
    /// The routers it may still pass.
    pub hop_limit: u8,
    /// How long it says all is that follows its header of 40 bytes.
    pub payload_length: Bytes<u16>,
    /// The number that packets handled alike share; 0 for none.
    pub flow_label: u32,
    /// Where this fragment begins in the whole packet; none for a packet without a fragment header.
    pub fragment_offset: Option<Bytes<u16>>,
}
