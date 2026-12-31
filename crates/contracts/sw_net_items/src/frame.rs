//! A captured frame.

use crate::interface::{COMMENT_MAX, INTERFACE_NAME_MAX};
use core::fmt;
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Bytes, IndexFrom1};

/// The path of a frame's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const FRAME_PATH: &str = "Frame";
/// The label of the frames track of a capture.
pub const FRAMES_LABEL: &str = "Packets";
/// Most bytes kept of one frame: the longest snapshot capture programs take by default. A longer one is cut to it, as a
/// capture with a smaller snapshot cuts it.
pub const FRAME_BYTES_MAX: usize = 262_144;

/// The number of a frame in its capture, from 1, in the order of the file: `frame.number`.
pub type FrameNumber = IndexFrom1<Item, u64>;

/// What a frame begins with, by the number the registry of link types gives it (tcpdump.org/linktypes.html).
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct LinkType(pub u16);

impl LinkType {
    /// The loopback of BSD: the address family in 4 bytes, in the byte order of the PC that captured.
    pub const NULL: Self = Self(0);
    /// Ethernet.
    pub const ETHERNET: Self = Self(1);
    /// An IPv4 or IPv6 packet with nothing before it.
    pub const RAW: Self = Self(101);
    /// The header Linux makes for a capture of every interface.
    pub const LINUX_SLL: Self = Self(113);
    /// USB on Linux, with the header of 48 bytes.
    pub const USB_LINUX: Self = Self(189);
    /// USB on Linux, with the header of 64 bytes.
    pub const USB_LINUX_MMAPPED: Self = Self(220);
    /// CAN frames of Linux.
    pub const CAN_SOCKETCAN: Self = Self(227);
    /// USB on Windows, as USBPcap captures it.
    pub const USBPCAP: Self = Self(249);
    /// The second version of [Self::LINUX_SLL].
    pub const LINUX_SLL2: Self = Self(276);
}

impl fmt::Display for LinkType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match *self {
            Self::NULL => "loopback",
            Self::ETHERNET => "Ethernet",
            Self::RAW => "raw IP",
            Self::LINUX_SLL => "Linux cooked",
            Self::USB_LINUX | Self::USB_LINUX_MMAPPED | Self::USBPCAP => "USB",
            Self::CAN_SOCKETCAN => "CAN",
            Self::LINUX_SLL2 => "Linux cooked v2",
            Self(number) => return write!(f, "link type {number}"),
        };
        f.write_str(name)
    }
}

/// One captured frame: an instant item of a capture's frames track, at the time the capture gives it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Frame<'i> {
    /// Its number.
    pub number: FrameNumber,
    /// What its bytes begin with.
    pub link: LinkType,
    /// The interface it was captured on, as the file counts them from 0.
    pub interface: u32,
    /// Whether the capture says when it came. One without a time stands where the frame before it does.
    pub timed: bool,
    /// How long it was on the wire; more than `data` holds where the capture cut it.
    pub length: Bytes<u32>,
    /// Its bytes as captured.
    pub data: MaxLen<RefVec<'i, u8>, FRAME_BYTES_MAX>,
    /// The name of its interface, such as `eth0`, where the file says it.
    pub interface_name: Option<MaxLen<&'i str, INTERFACE_NAME_MAX>>,
    /// What people noted on it; several comments are a line each.
    pub comment: Option<MaxLen<&'i str, COMMENT_MAX>>,
}
