//! Network commands: the packets of a capture, read by a display filter (NET-1).
//!
//! [NetApi] is the `net` area of the command API root (`sw_api`). A capture is a frames track, which `session.tapes.open_file`
//! makes of a pcap or pcapng file. Its headers, its connections and what is wrong in it are tracks of their own beside it:
//! `capture.items` reads those.
#![cfg_attr(not(feature = "std"), no_std)]

use sw_api_types::{LookupError, SessionTime, TrackRef};
use sw_capture_api::ItemPlace;
use sw_layouts_api::{OpenedWidget, WidgetPlace};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index, IndexFrom1};

/// Longest display filter, in bytes.
pub const PACKET_FILTER_MAX: usize = 1024;
/// Most packets of one page.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const PACKETS_PAGE_MAX: usize = 200;
/// Longest text in a column of a packet, in bytes.
pub const PACKET_TEXT_MAX: usize = 128;
/// Longest value in a row of a packet's tree, in bytes.
pub const PACKET_VALUE_MAX: usize = 1024;
/// Most rows of the tree of one packet. A packet with more says so with `is_whole`.
pub const PACKET_ROWS_MAX: usize = 512;
/// Most bytes of a packet given with its tree.
pub const PACKET_BYTES_MAX: usize = 16_384;
/// Most fields a filter can name.
pub const PACKET_FIELDS_MAX: usize = 1024;
/// Longest name of a field, in bytes.
pub const PACKET_FIELD_MAX: usize = 64;

/// Commands that read the packets of a capture.
#[ww_trait(local = "Net")]
pub trait NetApi {
    /// The packets of the frames track `track` that pass `filter`, a line each, after the packet `after`. The filter is an
    /// expression over the fields that `fields` lists, such as `udp.port == 53`; an empty one passes every packet. One
    /// page looks at so many packets at most, so a page may hold few or none and still have a `next`.
    #[effect(read)]
    fn packets(
        track: TrackRef,
        filter: MaxLen<&'i str, PACKET_FILTER_MAX>,
        after: Option<ItemPlace>,
        limit: u16,
    ) -> Result<PacketPage<'i>, NetError<'i>>;

    /// Opens the Packets panel on the frames track `track` with `filter` in force. With `asks` it asks the person for the
    /// filter of a lane: the filter line takes the keyboard, and a button beside it makes the lane of what they enter.
    /// Without a `place` an agent that runs in a tile gets it beside that tile, any other caller as a tab.
    #[effect(edit)]
    fn open(
        track: TrackRef,
        filter: MaxLen<&'i str, PACKET_FILTER_MAX>,
        asks: bool,
        place: Option<WidgetPlace>,
    ) -> Result<OpenedWidget<'i>, NetError<'i>>;

    /// The packets of the connection at `item`, an item of a track of connections: the frames track they are on and the
    /// filter they pass, for `packets`, `open` and a lane of `session.analyses.start`.
    #[effect(read)]
    fn connection(item: ItemPlace) -> Result<PacketsOf<'i>, NetError<'i>>;

    /// One packet in full: its layers and their fields as a tree, each with its place in the bytes, and the bytes.
    #[effect(read)]
    fn packet(packet: ItemPlace) -> Result<PacketDetail<'i>, NetError<'i>>;

    /// Whether `filter` is one that `packets` takes; else what is wrong with it and where.
    #[effect(read)]
    fn check_filter(filter: MaxLen<&'i str, PACKET_FILTER_MAX>) -> Result<(), NetError<'i>>;

    /// The fields a filter can name, layer by layer.
    #[effect(read)]
    fn fields() -> Result<MaxLen<RefVec<'i, PacketField<'i>>, PACKET_FIELDS_MAX>, NetError<'i>>;
}

/// Packets of a frames track by what they have in common.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PacketsOf<'i> {
    /// The frames track they are on.
    pub track: TrackRef,
    /// The filter they pass, such as `tcp.stream == 3`.
    pub filter: MaxLen<&'i str, PACKET_FILTER_MAX>,
}

/// One page of packets.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PacketPage<'i> {
    /// The packets, in the order of time.
    pub packets: MaxLen<RefVec<'i, PacketLine<'i>>, PACKETS_PAGE_MAX>,
    /// The last packet looked at, from which the next page goes on; `None` once the track is at its end.
    pub next: Option<ItemPlace>,
    /// How many packets this page looked at.
    pub looked_at: Count<Item, u32>,
}

/// A packet as a line of a table.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PacketLine<'i> {
    /// The packet, for `packet`.
    pub packet: ItemPlace,
    /// Its number in the capture, from 1.
    pub number: IndexFrom1<Item, u64>,
    /// When it came.
    pub at: SessionTime,
    /// Who sent it: the address of the innermost layer that has one; empty where none was read.
    pub source: MaxLen<&'i str, PACKET_TEXT_MAX>,
    /// Whom it is for, as `source`.
    pub destination: MaxLen<&'i str, PACKET_TEXT_MAX>,
    /// The innermost layer that was read, such as `UDP`.
    pub protocol: MaxLen<&'i str, PACKET_TEXT_MAX>,
    /// How long it was on the wire.
    pub length: Bytes<u32>,
    /// What it says in a few words.
    pub info: MaxLen<&'i str, PACKET_TEXT_MAX>,
    /// Something in it is wrong or missing; its tree says what.
    pub is_damaged: bool,
}

/// One packet in full.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PacketDetail<'i> {
    /// Its line.
    pub line: PacketLine<'i>,
    /// Its tree, each row before those within it.
    pub rows: MaxLen<RefVec<'i, PacketRow<'i>>, PACKET_ROWS_MAX>,
    /// Whether the rows are all there are.
    pub is_whole: bool,
    /// Its bytes as captured, cut to [PACKET_BYTES_MAX].
    pub bytes: MaxLen<RefVec<'i, u8>, PACKET_BYTES_MAX>,
    /// How many bytes the capture kept of it.
    pub kept: Bytes<u32>,
}

/// What a row of a packet's tree is.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum PacketRowKind {
    /// A layer; the fields of it follow, one deeper.
    Layer,
    /// A field, whose name a filter takes.
    Field,
    /// Something wrong with the packet.
    Trouble,
    /// Bytes that no layer read.
    Data,
}

/// A row of a packet's tree.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PacketRow<'i> {
    /// What it is.
    pub kind: PacketRowKind,
    /// How deep it lies, 0 for a layer.
    pub depth: Index<Item, u8>,
    /// The name of the layer or the field in a filter; empty for a row that has none.
    pub name: MaxLen<&'i str, PACKET_FIELD_MAX>,
    /// What a person reads: `Source port`.
    pub label: MaxLen<&'i str, PACKET_TEXT_MAX>,
    /// Its value as text; empty for a layer. A long one is cut, its bytes are in the packet.
    pub value: MaxLen<&'i str, PACKET_VALUE_MAX>,
    /// Where it begins in the packet, from the first byte.
    pub at: Bytes<u32>,
    /// How many bytes it takes; 0 for a trouble.
    pub length: Bytes<u32>,
}

/// What the value of a field is, which decides what a filter compares it with.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum PacketFieldKind {
    /// A whole number, as `53` or `0x35`.
    Number,
    /// A yes or no, as `1` or `0`; named alone, it passes where it is a yes.
    Flag,
    /// A MAC address, as `02:00:5e:10:00:01`.
    Mac,
    /// An IPv4 address, as `192.0.2.1`, or a network, as `192.0.2.0/24`.
    Ipv4,
    /// An IPv6 address, as `2001:db8::1`, or a network, as `2001:db8::/32`.
    Ipv6,
    /// Bytes, as `de:ad`.
    Bytes,
    /// A group of fields, which passes where the packet has it.
    Group,
    /// Text in quotes, as `"eth0"`.
    Text,
}

/// A field a filter can name.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PacketField<'i> {
    /// Its name, as people know it from Wireshark: `tcp.srcport`.
    pub name: MaxLen<&'i str, PACKET_FIELD_MAX>,
    /// A name it shares with other fields, such as `tcp.port` for either port; empty where it has none.
    pub shared: MaxLen<&'i str, PACKET_FIELD_MAX>,
    /// What a person reads: `Source port`.
    pub label: MaxLen<&'i str, PACKET_TEXT_MAX>,
    /// What its value is.
    pub kind: PacketFieldKind,
}

/// Why no packets were read.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum NetError<'i> {
    /// The track, or the packet on it, is not there.
    Lookup {
        /// What was not found.
        lookup: LookupError,
    },
    /// The track holds no captured frames.
    NotPackets,
    /// The filter is none.
    BadFilter {
        /// Where in its text, in bytes from the first.
        at: Bytes<u32>,
        /// Why, in a sentence.
        why: MaxLen<&'i str, PACKET_TEXT_MAX>,
    },
    /// The filter is right, but this version cannot run a part of it.
    NotYet {
        /// Where in its text, in bytes from the first.
        at: Bytes<u32>,
        /// Which part.
        what: MaxLen<&'i str, PACKET_TEXT_MAX>,
    },
    /// The filter asks for a connection by its number, as `tcp.stream`, and the numbers of these packets are not known.
    NoConnections {
        /// Why, and what to do.
        why: MaxLen<&'i str, PACKET_TEXT_MAX>,
    },
    /// The item is no connection of a capture that is there.
    NotAConnection,
    /// The panel did not open.
    NotOpened {
        /// Why.
        why: MaxLen<&'i str, PACKET_TEXT_MAX>,
    },
}
ww_api::api_error!(NetError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(NetErrorOwned);

#[cfg(feature = "std")]
impl core::fmt::Display for NetErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Lookup { lookup } => lookup.fmt(f),
            Self::NotPackets => f.write_str("the track holds no captured frames"),
            Self::BadFilter { at, why } => write!(f, "no filter, at byte {}: {}", at.get(), **why),
            Self::NotYet { at, what } => write!(f, "this version does not filter by {} yet, at byte {}", **what, at.get()),
            Self::NoConnections { why } => f.write_str(why),
            Self::NotAConnection => f.write_str("the item is no connection of a capture that is there"),
            Self::NotOpened { why } => write!(f, "the panel did not open: {}", **why),
            Self::Unknown(_) => f.write_str("no packets, for a reason this program does not know"),
        }
    }
}

/// `Net`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::NetApi, local_trait = "Net");
}
#[cfg(feature = "local")]
pub use local::{Net, NetDyn};
