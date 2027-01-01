//! The text of a link: where the endpoint of a share is reached, by which key, and the secret that opens it.
//!
//! `https://scopewright.vhrd.tech/s#` and then, in base64 for addresses, a version byte, the endpoint's key, the secret and
//! entries, each a tag, a length and that many bytes. The part after `#` is never sent to a web server. A reader passes over
//! an entry whose tag it does not know.

use crate::secret::Secret;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use core::net::{IpAddr, SocketAddr};
use sw_share_api::{LINK_MAX, LINK_PREFIX as PREFIX};
use zeroize::Zeroizing;

/// The version of the bytes behind it.
const VERSION: u8 = 1;
/// The entry of a relay: its address as text.
const RELAY: u8 = 1;
/// The entry of a direct address: the IP address in 4 or 16 bytes, then the port in 2, big endian.
const ADDRESS: u8 = 2;
/// Most direct addresses a link holds, and an app dials.
pub(crate) const ADDRESSES_MAX: usize = 8;
/// Longest address of a relay, in bytes: an entry's length is one byte.
pub(crate) const RELAY_MAX: usize = u8::MAX as usize;

/// What a link says.
pub(crate) struct Link {
    /// The key of the share's endpoint.
    pub(crate) key: [u8; 32],
    /// What opens it.
    pub(crate) secret: Secret,
    /// The relay the two meet at.
    pub(crate) relay: Option<String>,
    /// Where the endpoint is reached without one.
    pub(crate) addresses: Vec<SocketAddr>,
}

impl Link {
    /// The text of the link.
    pub(crate) fn text(&self) -> Zeroizing<String> {
        let mut bytes = Zeroizing::new(vec![VERSION]);
        bytes.extend_from_slice(&self.key);
        bytes.extend_from_slice(self.secret.bytes());
        if let Some(relay) = &self.relay {
            entry(&mut bytes, RELAY, relay.as_bytes());
        }
        for address in self.addresses.iter().take(ADDRESSES_MAX) {
            let port = address.port().to_be_bytes();
            match address.ip() {
                IpAddr::V4(ip) => entry(&mut bytes, ADDRESS, &[&ip.octets()[..], &port].concat()),
                IpAddr::V6(ip) => entry(&mut bytes, ADDRESS, &[&ip.octets()[..], &port].concat()),
            }
        }
        let mut text = Zeroizing::new(PREFIX.to_owned());
        URL_SAFE_NO_PAD.encode_string(&*bytes, &mut text);
        text
    }

    /// The link that `text` holds; `None` where it is none.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.len() > LINK_MAX {
            return None;
        }
        let bytes = Zeroizing::new(URL_SAFE_NO_PAD.decode(text.strip_prefix(PREFIX)?).ok()?);
        let (mut link, rest) = Self::head(&bytes)?;
        link.take_entries(rest)?;
        (link.relay.is_some() || !link.addresses.is_empty()).then_some(link)
    }

    /// The link whose key and secret `bytes` start with, still without a way to it, and the entries after them.
    fn head(bytes: &[u8]) -> Option<(Self, &[u8])> {
        let (&version, rest) = bytes.split_first()?;
        if version != VERSION {
            return None;
        }
        let (&key, rest) = rest.split_first_chunk::<32>()?;
        let (secret, rest) = rest.split_at_checked(Secret::LEN)?;
        let link = Self {
            key,
            secret: Secret::of(secret)?,
            relay: None,
            addresses: Vec::new(),
        };
        Some((link, rest))
    }

    /// Takes the relay and the addresses that `rest` names; `None` where an entry is cut or names none.
    fn take_entries(&mut self, mut rest: &[u8]) -> Option<()> {
        while let Some((&tag, after)) = rest.split_first() {
            let (&len, after) = after.split_first()?;
            let (value, after) = after.split_at_checked(usize::from(len))?;
            rest = after;
            match tag {
                RELAY => self.relay = Some(relay(value)?),
                ADDRESS if self.addresses.len() < ADDRESSES_MAX => self.addresses.push(address(value)?),
                _ => {}
            }
        }
        Some(())
    }
}

/// Adds the entry `tag` with `value`, which is at most 255 bytes long.
fn entry(bytes: &mut Vec<u8>, tag: u8, value: &[u8]) {
    let Ok(len) = u8::try_from(value.len()) else {
        unreachable!("a relay is at most RELAY_MAX long and an address 18 bytes");
    };
    bytes.extend_from_slice(&[tag, len]);
    bytes.extend_from_slice(value);
}

/// The relay an entry names: only one spoken to over TLS.
fn relay(value: &[u8]) -> Option<String> {
    let relay = core::str::from_utf8(value).ok()?;
    let is_plain = relay.chars().all(|c| c.is_ascii_graphic());
    (is_plain && relay.starts_with("https://")).then(|| relay.to_owned())
}

/// The address an entry names, where one PC can listen at it.
fn address(value: &[u8]) -> Option<SocketAddr> {
    let (ip, port) = value.split_last_chunk::<2>()?;
    let ip = match ip.len() {
        4 => IpAddr::from(<[u8; 4]>::try_from(ip).ok()?),
        _ => IpAddr::from(<[u8; 16]>::try_from(ip).ok()?),
    };
    let port = u16::from_be_bytes(*port);
    let is_one = !ip.is_unspecified() && !ip.is_multicast() && ip != IpAddr::from([255; 4]) && port != 0;
    is_one.then(|| SocketAddr::new(ip, port))
}

#[cfg(test)]
mod tests {
    use super::{Link, PREFIX, Secret};
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use sw_share_api::is_link;

    fn link() -> Link {
        Link {
            key: [7; 32],
            secret: Secret::of(&[9; 16]).expect("16 bytes"),
            relay: Some("https://relay.example/".to_owned()),
            addresses: vec!["192.0.2.1:4000".parse().expect("v4"), "[2001:db8::1]:4001".parse().expect("v6")],
        }
    }

    /// The text of a link with `bytes` behind its key and secret.
    fn with(bytes: &[u8]) -> String {
        let head = [&[1][..], &[7; 32], &[9; 16], bytes].concat();
        format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(head))
    }

    #[test]
    fn a_link_reads_back() {
        let read = Link::read(&format!("  {}\n", *link().text())).expect("a link");
        assert_eq!((read.key, read.secret.bytes()), ([7; 32], &[9; 16]));
        assert_eq!((read.relay, read.addresses), (link().relay, link().addresses));
        assert!(is_link(&link().text()));
        assert!(!is_link("https://scopewright.vhrd.tech/other"));
    }

    #[test]
    fn what_is_no_link_is_refused_whole() {
        let address = [2, 6, 192, 0, 2, 1, 15, 160];
        assert!(Link::read(&with(&address)).is_some());
        assert!(Link::read(&with(&[&[9, 1, 0][..], &address].concat())).is_some(), "an unknown entry is passed over");
        for (why, text) in [
            ("no way to the other PC", with(&[])),
            ("an entry cut short", with(&address[..5])),
            ("a multicast address", with(&[2, 6, 224, 0, 0, 1, 15, 160])),
            ("port 0", with(&[2, 6, 192, 0, 2, 1, 0, 0])),
            ("a relay without TLS", with(b"\x01\x0ehttp://a.test/")),
            ("another version", with(&address).replacen("s#A", "s#B", 1)),
            ("too long", format!("{}{}", with(&address), "A".repeat(2000))),
            ("no link at all", "hello".to_owned()),
        ] {
            assert!(Link::read(&text).is_none(), "{why}");
        }
    }
}
