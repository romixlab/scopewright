//! What the header of a USB packet says.

use crate::{UsbSetup, UsbStatus};
use core::fmt;
use sw_net_items::FrameNumber;
use ww_api::prelude::*;
use ww_si::Bytes;

/// The path of a USB header's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const USB_PATH: &str = "Usb";

/// The kind of a transfer.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum UsbTransfer {
    /// A stream at a steady rate, whose lost packets are not sent again.
    Isochronous,
    /// Small packets the device is asked for at a steady interval.
    Interrupt,
    /// A request with its answer.
    Control,
    /// Data as fast as the bus has room.
    Bulk,
}

impl fmt::Display for UsbTransfer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Isochronous => "isochronous",
            Self::Interrupt => "interrupt",
            Self::Control => "control",
            Self::Bulk => "bulk",
            Self::Unknown(_) => "unknown",
        })
    }
}

/// When in the life of its transfer a packet was captured.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum UsbPhase {
    /// A program hands the transfer over.
    Submit,
    /// The transfer is over.
    Complete,
    /// The system could not take the transfer.
    Refused,
}

impl fmt::Display for UsbPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Submit => "submit",
            Self::Complete => "complete",
            Self::Refused => "refused",
            Self::Unknown(_) => "unknown",
        })
    }
}

/// An endpoint of a device: `1.5.2 in` is endpoint 2 of the device 5 on bus 1, which sends to the PC.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct UsbEndpoint {
    /// The number of the bus on the PC.
    pub bus: u16,
    /// The address of the device on its bus; 0 until it is given one.
    pub device: u16,
    /// The number of the endpoint in the device.
    pub number: u8,
    /// Whether it sends to the PC.
    pub is_in: bool,
}

impl fmt::Display for UsbEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.bus, self.device, self.number)
    }
}

/// The header of a USB packet.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Usb {
    /// The frame it is in.
    pub frame: FrameNumber,
    /// The number of its transfer: the same in the packet that begins one and in the one that ends it, and used again
    /// for a later one.
    pub transfer: u64,
    /// When it was captured.
    pub phase: UsbPhase,
    /// The kind of its transfer.
    pub kind: UsbTransfer,
    /// The endpoint it is for or from.
    pub endpoint: UsbEndpoint,
    /// The data asked for in a packet that begins a transfer, the data that went over in one that ends it.
    pub length: Bytes<u32>,
    /// How the transfer ended; none in a packet that begins one.
    pub status: Option<UsbStatus>,
    /// The request of a control transfer, where the packet has it.
    pub setup: Option<UsbSetup>,
}
