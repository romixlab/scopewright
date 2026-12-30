//! The checksum of the internet protocols (RFC 1071).

use sw_items::net::IpAddress;

/// The sum of 16-bit words that IPv4, ICMP, TCP and UDP check themselves with.
#[derive(Debug, Clone, Copy, Default)]
pub struct Checksum(u64);

impl Checksum {
    /// The sum over what TCP, UDP and ICMPv6 add before their own bytes: the `addresses`, the protocol and the `length`.
    pub fn of_ip((from, to): (IpAddress, IpAddress), protocol: u8, length: u32) -> Self {
        let mut sum = Self::default();
        for address in [from, to] {
            match address {
                IpAddress::V4(address) => sum.add(&address.0),
                IpAddress::V6(address) => sum.add(&address.0),
                IpAddress::Unknown(_) => {}
            }
        }
        sum.add(&length.to_be_bytes());
        sum.add(&[0, protocol]);
        sum
    }

    /// Adds `bytes`, which begin at an even place; an odd last one counts as if a 0 followed.
    pub fn add(&mut self, bytes: &[u8]) {
        let (pairs, last) = bytes.as_chunks::<2>();
        let sum: u64 = pairs.iter().map(|pair| u64::from(u16::from_be_bytes(*pair))).sum();
        let last = last.first().map_or(0, |last| u64::from(*last) << 8);
        self.0 = self.0.saturating_add(sum).saturating_add(last);
    }

    /// Whether bytes that hold their own checksum are as they were sent.
    pub fn holds(self) -> bool {
        let mut sum = self.0;
        while sum > 0xffff {
            sum = (sum & 0xffff) + (sum >> 16);
        }
        sum == 0xffff
    }
}
