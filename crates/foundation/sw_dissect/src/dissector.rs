//! What a dissector is, and what it answers.

use crate::{Field, Layer, Stop};
use sw_items::net::LinkType;

/// A number that says which protocol comes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// The first layer of a frame of this link type.
    Link(LinkType),
    /// An EtherType, as Ethernet, VLAN tags and Linux's cooked header name what they carry.
    EtherType(u16),
    /// The number of a protocol in IP.
    IpProtocol(u8),
    /// A TCP port.
    TcpPort(u16),
    /// A UDP port.
    UdpPort(u16),
}

/// What follows a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Nothing is left to read: the rest, if any, is data.
    Done,
    /// The rest is the protocol that has this claim, else data.
    Carries(Claim),
    /// The rest is the protocol that has the first of these claims anybody has, else data: the two ports of a segment.
    Either(Claim, Claim),
}

/// The dissector of one protocol: a `static` of its module.
///
/// It reads one layer of one frame and keeps nothing between two frames. What takes several, such as a stream put together
/// of TCP segments, is no dissector: it is a decoder over the layer tracks that writes a track of whole messages, each
/// naming its frames, and a message is then read by a dissector as a frame is.
pub struct Dissector {
    /// Its name in filters, `tcp`: also what every one of its fields begins with.
    pub name: &'static str,
    /// What a person reads: `TCP`.
    pub title: &'static str,
    /// What it takes; no other dissector has the same.
    pub claims: &'static [Claim],
    /// Every field it may tell.
    pub fields: &'static [&'static Field],
    /// Reads the layer: tells its fields, and says what follows. The bytes left unread are what it carries.
    pub dissect: fn(&mut Layer<'_, '_>) -> Result<Next, Stop>,
}

impl core::fmt::Debug for Dissector {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Dissector").field("name", &self.name).finish_non_exhaustive()
    }
}
