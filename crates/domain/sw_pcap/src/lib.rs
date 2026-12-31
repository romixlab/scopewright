//! Captures of packets read from pcap and pcapng files (NET-2).
//!
//! [Reader] gives the packets of a file one after another: what each begins with (its [LinkType]), its interface, its
//! time in UTC to the nanosecond, its bytes and its length on the wire. It knows no protocol, so a file of CAN or USB
//! packets reads as well as one of Ethernet frames. Both byte orders, times of any resolution, and several interfaces and
//! sections of a pcapng file are read; a file of any size is read in the memory of its longest packet.
//!
//! [add] puts it into a module of file readers: the app takes a capture in as a track of frames.
//!
//! [Live] reads a capture that still runs, and gives the same items as a file of it.
//!
//! A file is untrusted: each length is checked before its use and every count has a limit named `_MAX`. A damaged or cut
//! file gives the packets before the damage, then the error.
//!
//! [Reader] is fed the bytes, so it runs in the worker, on a page and in a test alike.

mod classic;
mod error;
mod live;
mod module;
mod ng;
mod packet;
mod queue;
mod reader;
mod source;
mod text;

pub use error::PcapError;
pub use live::{HOLD, Live, LivePacket};
pub use module::{PACKETS, add, clock, items_of, share_read};
pub use packet::{Interface, Packet};
pub use reader::{Reader, Step};
pub use sw_net_items::{COMMENT_MAX, LinkType};
pub use text::Text;

/// The extensions of the files it reads, in lower case.
pub const EXTENSIONS: &[&str] = &["pcap", "pcapng", "cap"];
/// Most bytes of a packet or of a block that is read whole. No link has a frame as long; a longer one is damage.
pub const BLOCK_MAX: usize = 16 * 1_024 * 1_024;
/// Most interfaces of a file, over all of its sections.
pub const INTERFACES_MAX: usize = 4_096;
/// Longest name kept of an interface, in bytes.
pub const NAME_MAX: usize = sw_net_items::INTERFACE_NAME_MAX;
