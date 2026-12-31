//! The request of a control transfer (USB 2.0, chapter 9.3).

use core::fmt;
use ww_api::prelude::*;
use ww_si::Bytes;

/// The bits of [UsbSetup::request_type] that say whose request it is.
const OWNER: u8 = 0x60;
/// The request that asks for a descriptor, whose type is the high byte of its value.
const GET_DESCRIPTOR: u8 = 6;
/// The request that writes one.
const SET_DESCRIPTOR: u8 = 7;

/// The 8 bytes every control transfer begins with.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct UsbSetup {
    /// `bmRequestType`: bit 7 asks the device for data, bits 5 and 6 say whose request it is, the rest what of the device
    /// it is for.
    pub request_type: u8,
    /// `bRequest`, the number of the request.
    pub request: u8,
    /// `wValue`.
    pub value: u16,
    /// `wIndex`, often an interface or an endpoint.
    // spirit-level: allow(exact-units-plain-number) the name the standard gives it: what it holds depends on the request
    pub index: u16,
    /// `wLength`, the most data that follows.
    pub length: Bytes<u16>,
}

impl UsbSetup {
    /// The setup as it is on the wire, each number with its low byte first.
    pub const fn from_bytes([request_type, request, v0, v1, i0, i1, l0, l1]: [u8; 8]) -> Self {
        Self {
            request_type,
            request,
            value: u16::from_le_bytes([v0, v1]),
            index: u16::from_le_bytes([i0, i1]),
            length: Bytes::new(u16::from_le_bytes([l0, l1])),
        }
    }

    // spirit-level: allow(function-complexity) one name per request of the standard, a split would scatter them
    /// The name of the request where every device knows it, such as `GET_DESCRIPTOR`.
    pub const fn name(&self) -> Option<&'static str> {
        if self.request_type & OWNER != 0 {
            return None;
        }
        Some(match self.request {
            0 => "GET_STATUS",
            1 => "CLEAR_FEATURE",
            3 => "SET_FEATURE",
            5 => "SET_ADDRESS",
            GET_DESCRIPTOR => "GET_DESCRIPTOR",
            SET_DESCRIPTOR => "SET_DESCRIPTOR",
            8 => "GET_CONFIGURATION",
            9 => "SET_CONFIGURATION",
            10 => "GET_INTERFACE",
            11 => "SET_INTERFACE",
            12 => "SYNCH_FRAME",
            _ => return None,
        })
    }

    // spirit-level: allow(function-complexity) one name per type of descriptor, a split would scatter them
    /// The type of the descriptor the request is about; none for another request, or a type of a class of devices.
    pub const fn descriptor(&self) -> Option<&'static str> {
        if self.request_type & OWNER != 0 || !matches!(self.request, GET_DESCRIPTOR | SET_DESCRIPTOR) {
            return None;
        }
        let [kind, _] = self.value.to_be_bytes();
        Some(match kind {
            1 => "device",
            2 => "configuration",
            3 => "string",
            4 => "interface",
            5 => "endpoint",
            6 => "device qualifier",
            7 => "other speed configuration",
            15 => "binary object store",
            0x22 => "HID report",
            _ => return None,
        })
    }

    /// Whose request it is.
    const fn owner(self) -> &'static str {
        match self.request_type & OWNER {
            0 => "standard",
            0x20 => "class",
            0x40 => "vendor",
            _ => "reserved",
        }
    }
}

/// The request in a few words: `GET_DESCRIPTOR device`, or `vendor request 0x01` where no name is known.
impl fmt::Display for UsbSetup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.name(), self.descriptor()) {
            (Some(name), Some(descriptor)) => write!(f, "{name} {descriptor}"),
            (Some(name), None) => f.write_str(name),
            (None, _) => write!(f, "{} request 0x{:02x}", self.owner(), self.request),
        }
    }
}
