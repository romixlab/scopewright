//! How a transfer ended, in the numbers of the system that captured it.

use core::fmt;
use ww_api::prelude::*;

/// How a transfer ended.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum UsbStatus {
    /// The status of Linux: 0, or an error number below 0.
    Linux(i32),
    /// The `USBD_STATUS` of Windows.
    Windows(u32),
}

impl UsbStatus {
    /// Whether the transfer went as it should.
    pub const fn is_well(&self) -> bool {
        matches!(self, Self::Linux(0) | Self::Windows(0))
    }

    /// What it means, in a word or two; none for a number not known here.
    pub const fn meaning(&self) -> Option<&'static str> {
        match self {
            Self::Linux(number) => linux(*number),
            Self::Windows(number) => windows(*number),
            Self::Unknown(_) => None,
        }
    }
}

// spirit-level: allow(function-complexity) one meaning per error number, a split would scatter them
/// The error numbers of Linux as its USB stack uses them (Documentation/driver-api/usb/error-codes.rst).
const fn linux(number: i32) -> Option<&'static str> {
    Some(match number {
        0 => "done",
        -2 => "unlinked (ENOENT)",
        -18 => "partly done (EXDEV)",
        -19 => "device removed (ENODEV)",
        -32 => "stalled (EPIPE)",
        -62 => "no answer in time (ETIME)",
        -63 => "PC too slow to send (ENOSR)",
        -70 => "PC too slow to receive (ECOMM)",
        -71 => "protocol error (EPROTO)",
        -75 => "more data than asked for (EOVERFLOW)",
        -84 => "damaged on the wire (EILSEQ)",
        -104 => "cancelled (ECONNRESET)",
        -108 => "device or its driver gone (ESHUTDOWN)",
        -110 => "timed out (ETIMEDOUT)",
        -115 => "under way (EINPROGRESS)",
        -121 => "less data than asked for (EREMOTEIO)",
        _ => return None,
    })
}

/// The `USBD_STATUS` values of `usb.h` of the Windows driver kit.
const fn windows(number: u32) -> Option<&'static str> {
    Some(match number {
        0 => "done",
        0x4000_0000 => "under way",
        0xc000_0001 => "damaged on the wire",
        0xc000_0004 => "stalled",
        0xc000_0005 => "device does not answer",
        0xc000_0008 => "more data than asked for",
        0xc000_0009 => "less data than asked for",
        0xc000_7000 => "device removed",
        0xc001_0000 => "cancelled",
        _ => return None,
    })
}

impl fmt::Display for UsbStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.meaning(), self) {
            (Some(meaning), _) => f.write_str(meaning),
            (None, Self::Linux(number)) => write!(f, "error {number}"),
            (None, Self::Windows(number)) => write!(f, "status 0x{number:08x}"),
            (None, Self::Unknown(_)) => f.write_str("unknown"),
        }
    }
}
