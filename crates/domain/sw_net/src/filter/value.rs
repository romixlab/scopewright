//! The values a filter compares fields with.

use core::cmp::Ordering;
use core::net::{Ipv4Addr, Ipv6Addr};
use sw_dissect::{Value, ValueKind};

/// Bytes of a MAC address.
const MAC_LENGTH: usize = 6;

/// How two values compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Compare {
    Equal,
    Unequal,
    Less,
    Greater,
    AtMost,
    AtLeast,
}

impl Compare {
    /// Whether a field that stands as `order` to the value is what the comparison looks for; [Self::Unequal] looks for an
    /// equal one, which fails it.
    pub(super) fn finds(self, order: Ordering) -> bool {
        match self {
            Self::Equal | Self::Unequal => order.is_eq(),
            Self::Less => order.is_lt(),
            Self::Greater => order.is_gt(),
            Self::AtMost => order.is_le(),
            Self::AtLeast => order.is_ge(),
        }
    }
}

/// A value as a filter writes it. Two of one kind of field are in the order the fields are.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Literal {
    /// A number; a flag is 1 or 0.
    Number(u64),
    /// A number that may be below 0.
    Signed(i64),
    /// Bytes, an address of any kind, or the bytes of a text.
    Bytes(Vec<u8>),
    /// The addresses that begin alike.
    Network {
        /// The first of them.
        first: Vec<u8>,
        /// The bits in which they are alike.
        mask: Vec<u8>,
    },
}

impl Literal {
    /// Reads `text` as the value of a field of kind `kind`; the parser reads a text itself, for its quotes.
    pub(super) fn read(text: &str, kind: ValueKind) -> Option<Self> {
        match kind {
            ValueKind::Number | ValueKind::Hex => number(text).map(Self::Number),
            ValueKind::Signed => signed(text).map(Self::Signed),
            ValueKind::Flag => flag(text).map(Self::Number),
            ValueKind::Mac => bytes(text).filter(|bytes| bytes.len() == MAC_LENGTH).map(Self::Bytes),
            ValueKind::Ipv4 => address(text, |text| Some(text.parse::<Ipv4Addr>().ok()?.octets().to_vec())),
            ValueKind::Ipv6 => address(text, |text| Some(text.parse::<Ipv6Addr>().ok()?.octets().to_vec())),
            ValueKind::Bytes => bytes(text).map(Self::Bytes),
            ValueKind::Text | ValueKind::Group => None,
        }
    }

    /// How `value` stands to this; an address in a network is equal to it. `None` where the two are of different kinds.
    pub(super) fn stands(&self, value: &Value<'_>) -> Option<Ordering> {
        match (self, value) {
            (Self::Number(number), Value::Number(value)) => Some(value.cmp(number)),
            (Self::Signed(number), Value::Signed(value)) => Some(value.cmp(number)),
            (Self::Number(number), Value::Flag(value)) => Some(u64::from(*value).cmp(number)),
            (Self::Bytes(bytes), _) => bytes_of(value).map(|value| value.cmp(bytes.as_slice())),
            (Self::Network { first, mask }, _) => {
                let value = bytes_of(value)?.iter().zip(mask).map(|(byte, mask)| byte & mask);
                Some(value.cmp(first.iter().copied()))
            }
            _ => None,
        }
    }
}

/// One value of a set, or all from one to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Span {
    /// This value, or this network.
    One(Literal),
    /// From the first to the second, both included.
    Range(Literal, Literal),
}

impl Span {
    /// Whether `value` is in it.
    pub(super) fn holds(&self, value: &Value<'_>) -> bool {
        match self {
            Self::One(one) => one.stands(value).is_some_and(Ordering::is_eq),
            Self::Range(low, high) => low.stands(value).is_some_and(Ordering::is_ge) && high.stands(value).is_some_and(Ordering::is_le),
        }
    }
}

/// The bytes of `value`, of an address as it is on the wire, of a text in UTF-8; `None` for a value that is no bytes.
pub(super) fn bytes_of<'v>(value: &'v Value<'_>) -> Option<&'v [u8]> {
    match value {
        Value::Mac(address) => Some(&address.0),
        Value::Ipv4(address) => Some(&address.0),
        Value::Ipv6(address) => Some(&address.0),
        Value::Bytes(bytes) => Some(bytes),
        Value::Text(text) => Some(text.as_bytes()),
        Value::Number(_) | Value::Signed(_) | Value::Flag(_) | Value::Group => None,
    }
}

/// What a value of kind `kind` looks like, for who wrote another.
pub(super) fn expected(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Number | ValueKind::Hex => "a whole number is expected, as 53 or 0x35",
        ValueKind::Signed => "a whole number is expected, as -32 or 0",
        ValueKind::Flag => "a yes or no is expected, as 1 or 0",
        ValueKind::Mac => "a MAC address is expected, as 02:00:5e:10:00:01",
        ValueKind::Ipv4 => "an IPv4 address or network is expected, as 192.0.2.1 or 192.0.2.0/24",
        ValueKind::Ipv6 => "an IPv6 address or network is expected, as 2001:db8::1 or 2001:db8::/32",
        ValueKind::Bytes => "bytes are expected, two hex digits each, as 02:04",
        ValueKind::Text => "a text in quotes is expected, as \"eth0\"",
        ValueKind::Group => "a group of fields has no value",
    }
}

/// The number `text` is, in decimal or after `0x` in hexadecimal.
fn number(text: &str) -> Option<u64> {
    let hex = text.strip_prefix("0x").map(|hex| u64::from_str_radix(hex, 16).ok());
    hex.unwrap_or_else(|| text.parse().ok())
}

/// The number `text` is, below 0 after a hyphen.
fn signed(text: &str) -> Option<i64> {
    match text.strip_prefix('-') {
        Some(_) => text.parse().ok(),
        None => i64::try_from(number(text)?).ok(),
    }
}

/// The flag `text` is.
fn flag(text: &str) -> Option<u64> {
    match text {
        "true" => Some(1),
        "false" => Some(0),
        _ => number(text).filter(|number| *number <= 1),
    }
}

/// The bytes `text` is: two hex digits each, with a colon or a hyphen between two.
pub(super) fn bytes(text: &str) -> Option<Vec<u8>> {
    let between = if text.contains('-') { '-' } else { ':' };
    text.split(between)
        .map(|digits| {
            if digits.len() == 2 {
                u8::from_str_radix(digits, 16).ok()
            } else {
                None
            }
        })
        .collect()
}

/// The address `text` is, or the network after whose address a slash says how many bits are alike. `read` reads the
/// address.
fn address(text: &str, read: fn(&str) -> Option<Vec<u8>>) -> Option<Literal> {
    let Some((address, alike)) = text.split_once('/') else {
        return read(text).map(Literal::Bytes);
    };
    let address = read(address)?;
    let alike: usize = alike.parse().ok()?;
    if alike > address.len().saturating_mul(8) {
        return None;
    }
    let mask: Vec<u8> = (0..address.len()).map(|nth| mask(alike.saturating_sub(nth.saturating_mul(8)))).collect();
    let first = address.iter().zip(&mask).map(|(byte, mask)| byte & mask).collect();
    Some(Literal::Network { first, mask })
}

/// A byte whose first `ones` bits are set, all of them from 8 on.
fn mask(ones: usize) -> u8 {
    !u32::try_from(ones).ok().and_then(|ones| u8::MAX.checked_shr(ones)).unwrap_or(0)
}
