//! Display filters: an expression over the fields of a packet, with the names people know from Wireshark.
//!
//! [Filter::parse] reads the text, [Filter::passes] tells whether a frame passes.
//!
//! - A name alone passes where the packet has the layer or the field; a flag passes where it is set.
//! - `==`, `!=`, `<`, `>`, `<=`, `>=`, or `eq`, `ne`, `lt`, `gt`, `le`, `ge`, compare a field with a value of its kind: a
//!   number as `53` or `0x35`, a flag as `1` or `0`, an address, a network as `192.0.2.0/24`, bytes as `02:04`, a text as `"eth0"`. In a
//!   text `\"`, `\\` and `\n` are a quote, a backslash and the end of a line.
//! - `in {80, 443, 8000..8010}` passes where the field is one of the values or in one of the ranges, ends included.
//! - `contains 02:04` passes where the bytes of the field, or of a MAC address, have these in a row; `contains "eth"` where
//!   a text has this one in it, in the same case.
//! - `and`, `or` and `not`, or `&&`, `||` and `!`, join tests. `not` binds most strongly, then `and`, then `or`;
//!   parentheses group.
//!
//! `tcp.stream` and `udp.stream` are the number of the packet's connection, which its [Stream]s tell and not its bytes.
//!
//! A field that a packet does not have passes no comparison, not even `!=`; `not tcp.port == 80` does pass a packet without
//! TCP. A name several fields share, as `udp.port`, passes `!=` where none of them is equal, and any other comparison where
//! one of them passes it.
//!
//! The tests are those of [sw_filter], shared with every other track of items: this reads the grammar of packets, and gives
//! the names and the values of one.

mod parse;

use crate::fields::{TCP_STREAM, UDP_STREAM};
use crate::streams::Stream;
use crate::{frame_fields, input};
use sw_dissect::{DISSECTORS, Dissector, Field, Place, Sink, ValueKind, dissect};
use sw_filter::{Found, Kind, Named, Names, Value};
use sw_net_items::{FlowProtocol, Frame};

pub use sw_filter::FilterError;

const _: () = assert!(sw_filter::TEXT_MAX == sw_net_api::PACKET_FILTER_MAX, "packets take as long a filter as other items");

/// The layer every packet has.
const FRAME: &str = "frame";

/// A display filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter(sw_filter::Filter);

impl Filter {
    /// Reads the filter `text`; an empty one passes every packet.
    ///
    /// # Errors
    ///
    /// What is wrong with it, and where.
    pub fn parse(text: &str) -> Result<Self, FilterError> {
        parse::filter(text).map(Self)
    }

    /// Whether it asks for the connection of a packet, so that [Self::passes] needs the packet's.
    pub fn asks_streams(&self) -> bool {
        self.0.names().any(|name| [&TCP_STREAM, &UDP_STREAM].iter().any(|field| field.is_called(name)))
    }

    /// Whether `frame` passes, a packet of the connections `streams`: a filter that does not [ask](Self::asks_streams)
    /// for them takes none.
    pub fn passes(&self, frame: &Frame<'_>, streams: &[Stream]) -> bool {
        self.judge(frame, streams) == Some(true)
    }

    /// Whether `frame` [passes](Self::passes); `None` where a part that another language works out gives no answer for it.
    pub fn judge(&self, frame: &Frame<'_>, streams: &[Stream]) -> Option<bool> {
        if self.0.is_empty() {
            return Some(true);
        }
        let mut told = Told(self.0.found());
        told.0.layer(FRAME);
        for (field, value) in frame_fields(frame) {
            told.tell(field, &value);
        }
        for stream in streams {
            let field = match stream.protocol {
                FlowProtocol::Tcp => &TCP_STREAM,
                FlowProtocol::Udp => &UDP_STREAM,
                FlowProtocol::Unknown(_) => continue,
            };
            told.tell(field, &sw_dissect::Value::Number(stream.number.get().into()));
        }
        dissect(input(frame), &mut told);
        self.0.judge(&told.0)
    }

    /// Whether another language works out a part of it, which takes far longer.
    pub const fn is_slow(&self) -> bool {
        self.0.is_slow()
    }
}

/// A filter another language made of the names of [PacketNames].
impl From<sw_filter::Filter> for Filter {
    fn from(filter: sw_filter::Filter) -> Self {
        Self(filter)
    }
}

/// The layers and the fields a packet can have.
#[derive(Debug, Clone, Copy)]
pub struct PacketNames;

impl Names for PacketNames {
    fn find(&self, name: &str) -> Option<Named> {
        let field = crate::fields::all().find(|field| field.is_called(name));
        let is_layer = || name == FRAME || DISSECTORS.iter().any(|dissector| dissector.name == name);
        field.map(|field| Named::Field(kind_of(field.kind))).or_else(|| is_layer().then_some(Named::Layer))
    }
}

/// What the language compares a field of `kind` as.
const fn kind_of(kind: ValueKind) -> Kind {
    match kind {
        ValueKind::Number | ValueKind::Hex => Kind::Natural,
        ValueKind::Signed => Kind::Whole,
        ValueKind::Flag => Kind::Flag,
        ValueKind::Mac => Kind::Mac,
        ValueKind::Ipv4 => Kind::Ipv4,
        ValueKind::Ipv6 => Kind::Ipv6,
        ValueKind::Bytes => Kind::Bytes,
        ValueKind::Text => Kind::Text,
        ValueKind::Group => Kind::Group,
    }
}

/// What the filter was told of a frame: the listener of the one walk over it.
struct Told<'f>(Found<'f>);

impl Told<'_> {
    /// The frame has `field` of `value`.
    fn tell(&mut self, field: &Field, value: &sw_dissect::Value<'_>) {
        let value = match value {
            sw_dissect::Value::Number(number) => Value::Whole((*number).into()),
            sw_dissect::Value::Signed(number) => Value::Whole((*number).into()),
            sw_dissect::Value::Flag(set) => Value::Flag(*set),
            sw_dissect::Value::Mac(address) => Value::Bytes(&address.0),
            sw_dissect::Value::Ipv4(address) => Value::Bytes(&address.0),
            sw_dissect::Value::Ipv6(address) => Value::Bytes(&address.0),
            sw_dissect::Value::Bytes(bytes) => Value::Bytes(bytes),
            sw_dissect::Value::Text(text) => Value::Text(text),
            sw_dissect::Value::Group => Value::Group,
        };
        self.0.field(|name| field.is_called(name), &value);
    }
}

impl Sink for Told<'_> {
    fn enter(&mut self, dissector: &'static Dissector, _: usize) {
        self.0.layer(dissector.name);
    }

    fn field(&mut self, field: &'static Field, _: Place, value: sw_dissect::Value<'_>) {
        self.tell(field, &value);
    }
}
