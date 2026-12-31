//! ICMP for IPv4 (RFC 792) and for IPv6 (RFC 4443).

use super::FrameNumber;
use ww_api::prelude::*;

/// The path of an ICMP message's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const ICMP_PATH: &str = "net::Icmp";

/// A version of IP.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum IpVersion {
    /// Version 4.
    V4,
    /// Version 6.
    V6,
}

/// What an echo request and its reply share.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct IcmpEcho {
    /// The number of who asks.
    pub id: u16,
    /// The number of the request.
    pub sequence: u16,
}

/// An ICMP message.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Icmp {
    /// The frame it is in.
    pub frame: FrameNumber,
    /// The version of IP it belongs to: the types and codes of the two differ.
    pub version: IpVersion,
    /// What it is.
    pub message_type: u8,
    /// What it is more closely.
    pub code: u8,
    /// The numbers of an echo request or reply; none for any other.
    pub echo: Option<IcmpEcho>,
}
