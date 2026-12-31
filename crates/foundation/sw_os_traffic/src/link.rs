//! What the packets of a source begin with.

/// A link type by its number in the list of pcap and pcapng. The numbers stand here again so that the helper, which has
/// rights, links as few crates as it can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link(pub u16);

impl Link {
    /// Ethernet.
    pub const ETHERNET: Self = Self(1);
    /// An IP packet with nothing in front.
    pub const RAW: Self = Self(101);
    /// Wi-Fi with a radiotap header.
    pub const RADIOTAP: Self = Self(127);
    /// What usbmon says of a USB transfer, in 48 bytes.
    pub const USB_LINUX: Self = Self(189);
    /// A CAN frame as `SocketCAN` has it, its id most significant byte first.
    pub const CAN_SOCKETCAN: Self = Self(227);
}
