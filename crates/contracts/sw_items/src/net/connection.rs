//! A connection: all the traffic between two endpoints.

use super::IpAddress;
use core::fmt;
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index};

/// The path of a connection's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const CONNECTION_PATH: &str = "net::Connection";

/// The number of a connection among those of its protocol in a capture, from 0: `tcp.stream`, `udp.stream`.
pub type StreamNumber = Index<Item, u32>;

/// A protocol that has connections.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash),
    ww_repr = u4
)]
pub enum FlowProtocol {
    /// TCP.
    Tcp,
    /// UDP.
    Udp,
}

/// An end of a connection.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct Endpoint {
    /// Its address.
    pub address: IpAddress,
    /// Its port.
    pub port: u16,
}

/// One of the two ends of a connection.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum Side {
    /// The end [Connection::a].
    A,
    /// The end [Connection::b].
    B,
}

/// What one end of a connection sent.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Default))]
pub struct Traffic {
    /// Its packets.
    pub packets: Count<Item, u64>,
    /// The data in them, without any header.
    pub bytes: Bytes<u64>,
}

/// How far a connection got in what was captured.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ConnectionState {
    /// The protocol has no states, as UDP.
    Stateless,
    /// One end asked to open it and got no answer.
    Opening,
    /// It is open: the capture saw it open, or began in the middle of it.
    Open,
    /// One end sends no more.
    Closing,
    /// Both ends ended it.
    Closed,
    /// An end broke it off.
    Reset,
}

/// The traffic between two endpoints: a span item, from its first packet to its last.
///
/// The endpoints stand in one order whichever way a packet went: `a` is the lower by address, then by port.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Connection {
    /// The protocol.
    pub protocol: FlowProtocol,
    /// Its number among those of its protocol.
    pub stream: StreamNumber,
    /// The lower endpoint.
    pub a: Endpoint,
    /// The other endpoint.
    pub b: Endpoint,
    /// Who opened it: for TCP who sent the first SYN, for UDP who sent the first packet; none where the capture
    /// began in the middle of it.
    pub opened_by: Option<Side>,
    /// What `a` sent.
    pub from_a: Traffic,
    /// What `b` sent.
    pub from_b: Traffic,
    /// How far it got.
    pub state: ConnectionState,
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.address {
            IpAddress::V4(address) => write!(f, "{address}:{}", self.port),
            address => write!(f, "[{address}]:{}", self.port),
        }
    }
}

impl fmt::Display for FlowProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Tcp => "TCP",
            Self::Udp => "UDP",
            Self::Unknown(_) => "a protocol this version has no name for",
        })
    }
}
