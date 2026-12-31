//! The headers of Ethernet (IEEE 802.3) and of its VLAN tags (IEEE 802.1Q).

use super::{FrameNumber, MacAddress};
use ww_api::prelude::*;

/// The path of an Ethernet header's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const ETHERNET_PATH: &str = "net::Ethernet";
/// The path of a VLAN tag's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const VLAN_PATH: &str = "net::Vlan";

/// The header of an Ethernet frame.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Ethernet {
    /// The frame it is in.
    pub frame: FrameNumber,
    /// Whom the frame is for.
    pub destination: MacAddress,
    /// Who sent it.
    pub source: MacAddress,
    /// What follows, by its EtherType; none in a frame that says its length there (IEEE 802.3).
    pub ether_type: Option<u16>,
}

/// One VLAN tag of a frame, which may have several.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Vlan {
    /// The frame it is in.
    pub frame: FrameNumber,
    /// The VLAN, 0 to 4095.
    pub id: u16,
    /// The priority, 0 to 7.
    pub priority: u8,
    /// Whether the frame may be dropped first when there is no room.
    pub drop_eligible: bool,
    /// What follows, by its EtherType; below 1536 the length of the data instead (IEEE 802.3).
    pub ether_type: u16,
}
