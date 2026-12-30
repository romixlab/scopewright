//! Addresses, as text the way people write them.

use core::fmt;
use core::net::{Ipv4Addr, Ipv6Addr};
use ww_api::prelude::*;

/// A MAC address: `02:00:5e:10:00:01`.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct MacAddress(pub [u8; 6]);

/// An IPv4 address: `192.0.2.1`.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct Ipv4Address(pub [u8; 4]);

/// An IPv6 address, written in its short form: `2001:db8::1`.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct Ipv6Address(pub [u8; 16]);

/// An address of either version of IP.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash),
    ww_repr = u4
)]
pub enum IpAddress {
    /// Of version 4.
    V4(Ipv4Address),
    /// Of version 6.
    V6(Ipv6Address),
}

impl fmt::Display for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

impl fmt::Display for Ipv4Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ipv4Addr::from(self.0).fmt(f)
    }
}

impl fmt::Display for Ipv6Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ipv6Addr::from(self.0).fmt(f)
    }
}

impl fmt::Display for IpAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::V4(address) => address.fmt(f),
            Self::V6(address) => address.fmt(f),
            Self::Unknown(_) => f.write_str("an address of another kind"),
        }
    }
}
