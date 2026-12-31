//! Network packets (NET-1): the frames of a capture, the header of each layer in them, the connections they make up, and
//! what is wrong with them.
//!
//! A [Frame] is an instant item of a capture's frames track and holds the bytes as captured. Every layer the dissectors
//! read has a track of its own whose items hold only the fields worth filtering on; each names its frame by the
//! [FrameNumber], which the frame's item holds too, and stands at the frame's time. What an item leaves out is read from
//! the frame's bytes again when somebody looks, so it is never stored.
//!
//! No item says its time: an item of a file stands where its run does, and moves with it.
//!
//! Every type here is stored on tapes, so the crate is on a stable wire line ([WIRE], `w1.0` or later) and changes only as
//! wire_weaver's evolution rules allow (its docs, `evolution/versions.md`). A writer names the crate by [ITEMS].

#![cfg_attr(not(feature = "std"), no_std)]

mod address;
mod arp;
mod connection;
pub mod definitions;
mod ethernet;
mod frame;
mod icmp;
mod interface;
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
#[cfg(feature = "std")]
pub use interface::InterfaceOwned;
pub use interface::{COMMENT_MAX, INTERFACE_NAME_MAX, INTERFACE_PATH, INTERFACES_LABEL, Interface};
pub use ip::{IPV4_PATH, IPV6_PATH, Ipv4, Ipv6};
pub use transport::{TCP_PATH, Tcp, TcpFlags, UDP_PATH, Udp};
#[cfg(feature = "std")]
pub use trouble::TroubleOwned;
pub use trouble::{TROUBLE_PATH, Trouble, TroubleKind};

use sw_items::ItemCrate;
use ww_api::ww_version::{FullVersion, WireVersion};

/// The crate that names every item type here: the first half of an eventfull item type.
pub const ITEMS_CRATE: &str = "sw_net_items";

/// The crate's name and version, as a track names the crate of its item type.
pub const ITEMS_VERSION: FullVersion<'static> = ww_api::full_version!();

/// The wire version of every item type here, as `[package.metadata.wire_weaver]` in `Cargo.toml` declares it.
pub const WIRE: WireVersion = ww_api::wire_version!();

/// This crate, as a track and a run name it.
pub const ITEMS: ItemCrate = ItemCrate {
    version: ITEMS_VERSION,
    wire: WIRE,
    hash: &definitions::SOURCE_API_HASH,
    bundle: definitions::SOURCE_BUNDLE,
};

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;
