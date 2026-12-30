//! Network packets (NET-1): the frames of a capture, the header of each layer in them, the connections they make up, and
//! what is wrong with them.
//!
//! A [Frame] is an instant item of a capture's frames track and holds the bytes as captured. Every layer the dissectors
//! read has a track of its own whose items hold only the fields worth filtering on; each names its frame by the
//! [FrameNumber], which the frame's item holds too, and stands at the frame's time. What an item leaves out is read from
//! the frame's bytes again when somebody looks, so it is never stored.
//!
//! No item says its time: an item of a file stands where its run does, and moves with it.

mod address;
mod arp;
mod connection;
mod ethernet;
mod frame;
mod icmp;
mod ip;
mod transport;
mod trouble;

pub use address::{IpAddress, Ipv4Address, Ipv6Address, MacAddress};
pub use arp::{ARP_PATH, Arp};
pub use connection::{CONNECTION_PATH, Connection, ConnectionState, Endpoint, FlowProtocol, Side, StreamNumber, Traffic};
pub use ethernet::{ETHERNET_PATH, Ethernet, VLAN_PATH, Vlan};
#[cfg(feature = "std")]
pub use frame::FrameOwned;
pub use frame::{FRAME_BYTES_MAX, FRAME_PATH, FRAMES_LABEL, Frame, FrameNumber, LinkType};
pub use icmp::{ICMP_PATH, Icmp, IcmpEcho, IpVersion};
pub use ip::{IPV4_PATH, IPV6_PATH, Ipv4, Ipv6};
pub use transport::{TCP_PATH, Tcp, TcpFlags, UDP_PATH, Udp};
#[cfg(feature = "std")]
pub use trouble::TroubleOwned;
pub use trouble::{TROUBLE_PATH, Trouble, TroubleKind};
