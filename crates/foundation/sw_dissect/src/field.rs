//! The fields of a layer and their values.

use alloc::string::String;
use core::fmt;
use sw_net_items::{Ipv4Address, Ipv6Address, MacAddress};

/// A field a dissector can tell, declared once in its module.
#[derive(Debug, PartialEq, Eq)]
pub struct Field {
    /// Its name in a filter, as people know it from Wireshark: `tcp.srcport`.
    pub name: &'static str,
    /// The other names it goes by, each shared with other fields: `tcp.port` is either port.
    pub aliases: &'static [&'static str],
    /// What a person reads: `Source port`.
    pub label: &'static str,
    /// What its value is.
    pub kind: ValueKind,
}

impl Field {
    /// The field `name` of kind `kind` that a person reads as `label`.
    pub const fn new(name: &'static str, label: &'static str, kind: ValueKind) -> Self {
        Self { name, aliases: &[], label, kind }
    }

    /// This field, which `aliases` name too.
    #[must_use]
    pub const fn also(self, aliases: &'static [&'static str]) -> Self {
        Self { aliases, ..self }
    }

    /// Whether `name` is this field's own or one it shares.
    pub fn is_called(&self, name: &str) -> bool {
        self.name == name || self.aliases.contains(&name)
    }
}

/// What the value of a field is, which decides what a filter may compare it with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    /// A whole number, shown in base 10.
    Number,
    /// A whole number, shown in hex.
    Hex,
    /// A whole number that may be below 0.
    Signed,
    /// A yes or no.
    Flag,
    /// A MAC address.
    Mac,
    /// An IPv4 address.
    Ipv4,
    /// An IPv6 address.
    Ipv6,
    /// Plain bytes.
    Bytes,
    /// Text a person wrote.
    Text,
    /// No value of its own: a group of the fields in it.
    Group,
}

/// The value of a field in a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value<'b> {
    /// Of a [ValueKind::Number] or [ValueKind::Hex].
    Number(u64),
    /// Of a [ValueKind::Signed].
    Signed(i64),
    /// Of a [ValueKind::Flag].
    Flag(bool),
    /// Of a [ValueKind::Mac].
    Mac(MacAddress),
    /// Of a [ValueKind::Ipv4].
    Ipv4(Ipv4Address),
    /// Of a [ValueKind::Ipv6].
    Ipv6(Ipv6Address),
    /// Of a [ValueKind::Bytes].
    Bytes(&'b [u8]),
    /// Of a [ValueKind::Text].
    Text(&'b str),
    /// Of a [ValueKind::Group].
    Group,
}

impl Value<'_> {
    // spirit-level: allow(function-complexity) one text per kind of value, a split would scatter them
    /// The value as a person reads it in a field of kind `kind`; empty for a group.
    pub fn text(&self, kind: ValueKind) -> String {
        use alloc::format;
        use alloc::string::ToString;
        match self {
            Self::Number(number) if kind == ValueKind::Hex => format!("0x{number:04x}"),
            Self::Number(number) => number.to_string(),
            Self::Signed(number) => number.to_string(),
            Self::Flag(set) => if *set { "yes" } else { "no" }.to_string(),
            Self::Mac(address) => address.to_string(),
            Self::Ipv4(address) => address.to_string(),
            Self::Ipv6(address) => address.to_string(),
            Self::Bytes(bytes) => Hex(bytes).to_string(),
            Self::Text(text) => String::from(*text),
            Self::Group => String::new(),
        }
    }
}

/// Bytes in hex, a space between two: `01 a2 ff`.
struct Hex<'b>(&'b [u8]);

impl fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut gap = "";
        for byte in self.0 {
            write!(f, "{gap}{byte:02x}")?;
            gap = " ";
        }
        Ok(())
    }
}
