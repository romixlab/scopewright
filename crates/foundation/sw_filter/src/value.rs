//! The values a filter compares fields with.

use alloc::vec::Vec;
use core::cmp::Ordering;
use core::net::{Ipv4Addr, Ipv6Addr};

/// Bytes of a MAC address.
const MAC_LENGTH: usize = 6;

/// What the values of a field are, which decides what a filter may compare it with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Whole numbers from 0 on.
    Natural,
    /// Whole numbers, negative ones too.
    Whole,
    /// Numbers.
    Real,
    /// A yes or no.
    Flag,
    /// MAC addresses.
    Mac,
    /// IPv4 addresses.
    Ipv4,
    /// IPv6 addresses.
    Ipv6,
    /// Plain bytes.
    Bytes,
    /// Texts.
    Text,
    /// Not known before an item is read: the value written says what it is compared as.
    Any,
    /// No value of its own: a group of the fields in it.
    Group,
}

/// The value of a field of an item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value<'v> {
    /// A whole number.
    Whole(i128),
    /// A number.
    Real(f64),
    /// A yes or no.
    Flag(bool),
    /// Bytes, or an address as it is on the wire.
    Bytes(&'v [u8]),
    /// A text.
    Text(&'v str),
    /// Of a [Kind::Group].
    Group,
}

/// How two values compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    /// Equal; an address of a network is.
    Equal,
    /// Not equal.
    Unequal,
    /// Less.
    Less,
    /// More.
    Greater,
    /// Not more.
    AtMost,
    /// Not less.
    AtLeast,
}

impl Compare {
    /// The same comparison with its two sides changed over.
    #[must_use]
    pub const fn turned(self) -> Self {
        match self {
            Self::Equal => Self::Equal,
            Self::Unequal => Self::Unequal,
            Self::Less => Self::Greater,
            Self::Greater => Self::Less,
            Self::AtMost => Self::AtLeast,
            Self::AtLeast => Self::AtMost,
        }
    }

    /// Whether a field that stands as `order` to the value is what the comparison looks for; [Self::Unequal] looks for an
    /// equal one, which fails it.
    pub(crate) fn finds(self, order: Ordering) -> bool {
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
pub enum Literal {
    /// A whole number; a flag is 1 or 0.
    Whole(i128),
    /// A number with a part after its point.
    Real(Real),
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

/// A finite number a filter writes, in the order of its size.
#[derive(Debug, Clone, Copy)]
pub struct Real(f64);

impl Real {
    /// The number.
    pub(crate) const fn get(self) -> f64 {
        self.0
    }
}

impl PartialEq for Real {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Real {}

impl PartialOrd for Real {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Real {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl Literal {
    /// The finite `number` with a part after its point; `None` for one that is not finite.
    #[must_use]
    pub fn real(number: f64) -> Option<Self> {
        number.is_finite().then_some(Self::Real(Real(number)))
    }

    /// Whether it is a network, which is no end of a range.
    #[must_use]
    pub const fn is_network(&self) -> bool {
        matches!(self, Self::Network { .. })
    }

    /// Reads `text` as the value of a field of kind `kind`; a text is no value until its quotes are off.
    #[must_use]
    pub fn read(text: &str, kind: Kind) -> Option<Self> {
        match kind {
            Kind::Natural => number(text).map(Self::Whole),
            Kind::Whole => whole(text).map(Self::Whole),
            Kind::Real => whole(text).map(Self::Whole).or_else(|| real(text)),
            Kind::Any => any(text),
            Kind::Flag => flag(text).map(Self::Whole),
            Kind::Mac => bytes(text).filter(|bytes| bytes.len() == MAC_LENGTH).map(Self::Bytes),
            Kind::Ipv4 => address(text, ipv4),
            Kind::Ipv6 => address(text, ipv6),
            Kind::Bytes => bytes(text).map(Self::Bytes),
            Kind::Text | Kind::Group => None,
        }
    }

    /// How `value` stands to this; an address in a network is equal to it. `None` where the two are of different kinds.
    pub(crate) fn stands(&self, value: &Value<'_>) -> Option<Ordering> {
        match (self, value) {
            (Self::Whole(number), Value::Whole(value)) => Some(value.cmp(number)),
            (Self::Whole(number), Value::Flag(value)) => Some(i128::from(*value).cmp(number)),
            (Self::Whole(number), Value::Real(value)) => value.partial_cmp(&near(*number)),
            (Self::Real(number), Value::Real(value)) => value.partial_cmp(&number.0),
            (Self::Real(number), Value::Whole(value)) => near(*value).partial_cmp(&number.0),
            (Self::Bytes(bytes), _) => bytes_of(value).map(|value| value.cmp(bytes.as_slice())),
            (Self::Network { first, mask }, _) => {
                let value = bytes_of(value)?.iter().zip(mask).map(|(byte, mask)| byte & mask);
                Some(value.cmp(first.iter().copied()))
            }
            _ => None,
        }
    }

    /// The last value of a field of `kind` before this one, for a range without its end; `None` for one that is no number.
    #[must_use]
    pub fn before(self, kind: Kind) -> Option<Self> {
        match self {
            Self::Whole(number) if matches!(kind, Kind::Natural | Kind::Whole | Kind::Flag) => Some(Self::Whole(number - 1)),
            Self::Whole(number) => Self::real(near(number).next_down()),
            Self::Real(number) => Self::real(number.get().next_down()),
            Self::Bytes(_) | Self::Network { .. } => None,
        }
    }

    /// Whether it is more than `other`, a value of the same field.
    #[must_use]
    pub fn is_over(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Whole(own), Self::Real(other)) => near(*own) > other.0,
            (Self::Real(own), Self::Whole(other)) => own.0 > near(*other),
            _ => self > other,
        }
    }
}

/// One value of a set, or all from one to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    /// This value, or this network.
    One(Literal),
    /// From the first to the second, both included.
    Range(Literal, Literal),
}

impl Span {
    /// Whether `value` is in it.
    pub(crate) fn holds(&self, value: &Value<'_>) -> bool {
        match self {
            Self::One(one) => one.stands(value).is_some_and(Ordering::is_eq),
            Self::Range(low, high) => low.stands(value).is_some_and(Ordering::is_ge) && high.stands(value).is_some_and(Ordering::is_le),
        }
    }
}

/// The bytes of `value`, of a text in UTF-8; `None` for a value that is no bytes.
pub(crate) fn bytes_of<'v>(value: &'v Value<'_>) -> Option<&'v [u8]> {
    match value {
        Value::Bytes(bytes) => Some(bytes),
        Value::Text(text) => Some(text.as_bytes()),
        Value::Whole(_) | Value::Real(_) | Value::Flag(_) | Value::Group => None,
    }
}

/// What a value of kind `kind` looks like, for who wrote another.
#[must_use]
pub fn expected(kind: Kind) -> &'static str {
    match kind {
        Kind::Natural => "a whole number is expected, as 53 or 0x35",
        Kind::Whole => "a whole number is expected, as 53, -4 or 0x35",
        Kind::Real => "a number is expected, as 0.25, -4 or 0x35",
        Kind::Any => "a number, as 0.25 or 0x35, true, false, or a text in quotes is expected",
        Kind::Flag => "a yes or no is expected, as 1 or 0",
        Kind::Mac => "a MAC address is expected, as 02:00:5e:10:00:01",
        Kind::Ipv4 | Kind::Ipv6 => expected_address(kind == Kind::Ipv6),
        Kind::Bytes => "bytes are expected, two hex digits each, as 02:04",
        Kind::Text => "a text in quotes is expected, as \"eth0\"",
        Kind::Group => "a group of fields has no value",
    }
}

/// What an address of IPv4 looks like, or of IPv6 where `is_ipv6`.
const fn expected_address(is_ipv6: bool) -> &'static str {
    if is_ipv6 {
        "an IPv6 address or network is expected, as 2001:db8::1 or 2001:db8::/32"
    } else {
        "an IPv4 address or network is expected, as 192.0.2.1 or 192.0.2.0/24"
    }
}

/// `number` as a field that holds numbers has it.
#[expect(
    clippy::cast_precision_loss,
    reason = "a whole number past 2^53 is compared as near as an f64 holds it"
)]
pub(crate) const fn near(number: i128) -> f64 {
    number as f64
}

/// The number from 0 on that `text` is, in decimal or after `0x` in hexadecimal.
fn number(text: &str) -> Option<i128> {
    let hex = text.strip_prefix("0x").map(|hex| u64::from_str_radix(hex, 16).ok());
    hex.unwrap_or_else(|| text.parse().ok()).map(i128::from)
}

/// The whole number `text` is, a minus before a negative one.
fn whole(text: &str) -> Option<i128> {
    let negative = text.strip_prefix('-').map(|text| Some(-number(text)?));
    negative.unwrap_or_else(|| number(text))
}

/// The finite number `text` is, which begins with a digit or a minus.
fn real(text: &str) -> Option<Literal> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if !digits.starts_with(|letter: char| letter.is_ascii_digit()) {
        return None;
    }
    Literal::real(text.parse().ok()?)
}

/// The value `text` is where nothing says what its field holds: a flag, or a number.
fn any(text: &str) -> Option<Literal> {
    match text {
        "true" => Some(Literal::Whole(1)),
        "false" => Some(Literal::Whole(0)),
        _ => whole(text).map(Literal::Whole).or_else(|| real(text)),
    }
}

/// The flag `text` is.
fn flag(text: &str) -> Option<i128> {
    match text {
        "true" => Some(1),
        "false" => Some(0),
        _ => number(text).filter(|number| *number <= 1),
    }
}

/// The bytes `text` is: two hex digits each, with a colon or a hyphen between two.
#[must_use]
pub fn bytes(text: &str) -> Option<Vec<u8>> {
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

/// The bytes of the IPv4 address `text`.
fn ipv4(text: &str) -> Option<Vec<u8>> {
    text.parse::<Ipv4Addr>().ok().map(|address| address.octets().to_vec())
}

/// The bytes of the IPv6 address `text`.
fn ipv6(text: &str) -> Option<Vec<u8>> {
    text.parse::<Ipv6Addr>().ok().map(|address| address.octets().to_vec())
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
