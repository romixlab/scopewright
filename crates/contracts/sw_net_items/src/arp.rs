//! ARP over Ethernet for IPv4 (RFC 826).

use super::{FrameNumber, Ipv4Address, MacAddress};
use ww_api::prelude::*;

/// The path of an ARP packet's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const ARP_PATH: &str = "net::Arp";

/// An ARP packet that asks for or tells the MAC address of an IPv4 address.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Arp {
    /// The frame it is in.
    pub frame: FrameNumber,
    /// What it does: 1 asks, 2 answers.
    pub operation: u16,
    /// The MAC address of who sent it.
    pub sender_mac: MacAddress,
    /// The IPv4 address of who sent it.
    pub sender_ip: Ipv4Address,
    /// The MAC address asked for; zeros in a question.
    pub target_mac: MacAddress,
    /// The IPv4 address asked for.
    pub target_ip: Ipv4Address,
}
