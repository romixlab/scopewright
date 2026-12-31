//! Display filters: an expression over the fields of a packet, with the names people know from Wireshark.
//!
//! [Filter::parse] reads the text, [Filter::passes] tells whether a frame passes.
//!
//! - A name alone passes where the packet has the layer or the field; a flag passes where it is set.
//! - `==`, `!=`, `<`, `>`, `<=`, `>=`, or `eq`, `ne`, `lt`, `gt`, `le`, `ge`, compare a field with a value of its kind: a
//!   number as `53` or `0x35`, a flag as `1` or `0`, an address, a network as `192.0.2.0/24`, bytes as `02:04`.
//! - `in {80, 443, 8000..8010}` passes where the field is one of the values or in one of the ranges, ends included.
//! - `contains 02:04` passes where the bytes of the field, or of a MAC address, have these in a row.
//! - `and`, `or` and `not`, or `&&`, `||` and `!`, join tests. `not` binds most strongly, then `and`, then `or`;
//!   parentheses group.
//!
//! `tcp.stream` and `udp.stream` are the number of the packet's connection, which its [Stream]s tell and not its bytes.
//!
//! A field that a packet does not have passes no comparison, not even `!=`; `not tcp.port == 80` does pass a packet without
//! TCP. A name several fields share, as `udp.port`, passes `!=` where none of them is equal, and any other comparison where
//! one of them passes it.

mod check;
mod parse;
mod value;

use crate::fields::{TCP_STREAM, UDP_STREAM};
use crate::input;
use crate::streams::Stream;
use check::{Check, Found};
use sw_dissect::{FRAME_KEPT, FRAME_LENGTH, FRAME_NUMBER, Sink as _, Value, dissect};
use sw_items::net::{FlowProtocol, Frame};
use ww_si::units::Item;
use ww_si::{Bytes, Index};

/// Why a text is no filter that runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterError {
    /// It is no filter.
    Wrong {
        /// Where, in bytes from its first.
        at: Bytes<u32>,
        /// Why, in a sentence.
        why: String,
    },
    /// It is one, but this version cannot run a part of it.
    NotYet {
        /// Where, in bytes from its first.
        at: Bytes<u32>,
        /// Which part.
        what: &'static str,
    },
}

impl core::fmt::Display for FilterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Wrong { at, why } => write!(f, "no filter, at byte {}: {why}", at.get()),
            Self::NotYet { at, what } => write!(f, "this version does not filter by {what} yet, at byte {}", at.get()),
        }
    }
}

impl core::error::Error for FilterError {}

/// A display filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    /// What a packet has to be; none passes every packet.
    test: Option<Test>,
    /// What the test asks of single names, all answered by one walk over a frame.
    checks: Vec<Check>,
}

/// What a packet has to be. The parser limits how deep one lies in another.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Test {
    /// It passes this one of the filter's checks.
    Passes(Index<Item, u16>),
    /// It does not pass this.
    Not(Box<Test>),
    /// It passes each of these.
    All(Vec<Test>),
    /// It passes at least one of these.
    Any(Vec<Test>),
}

impl Test {
    /// Whether the packet that `found` is of passes.
    fn holds(&self, found: &Found<'_>) -> bool {
        match self {
            Self::Passes(nth) => found.passes(*nth),
            Self::Not(test) => !test.holds(found),
            Self::All(tests) => tests.iter().all(|test| test.holds(found)),
            Self::Any(tests) => tests.iter().any(|test| test.holds(found)),
        }
    }
}

impl Filter {
    /// Reads the filter `text`; an empty one passes every packet.
    ///
    /// # Errors
    ///
    /// What is wrong with it, and where.
    pub fn parse(text: &str) -> Result<Self, FilterError> {
        parse::filter(text)
    }

    /// Whether it asks for the connection of a packet, so that [Self::passes] needs the packet's.
    pub fn asks_streams(&self) -> bool {
        self.checks
            .iter()
            .any(|check| [&TCP_STREAM, &UDP_STREAM].iter().any(|field| field.is_called(&check.name)))
    }

    /// Whether `frame` passes, a packet of the connections `streams`: a filter that does not [ask](Self::asks_streams)
    /// for them takes none.
    pub fn passes(&self, frame: &Frame<'_>, streams: &[Stream]) -> bool {
        let Some(test) = &self.test else { return true };
        let mut found = Found::new(&self.checks);
        let of_frame = [
            (&FRAME_NUMBER, frame.number.get()),
            (&FRAME_LENGTH, frame.length.get().into()),
            (&FRAME_KEPT, frame.data.len() as u64),
        ];
        for (field, value) in of_frame {
            found.field(field, 0..0, Value::Number(value));
        }
        for stream in streams {
            let field = match stream.protocol {
                FlowProtocol::Tcp => &TCP_STREAM,
                FlowProtocol::Udp => &UDP_STREAM,
                FlowProtocol::Unknown(_) => continue,
            };
            found.field(field, 0..0, Value::Number(stream.number.get().into()));
        }
        dissect(input(frame), &mut found);
        test.holds(&found)
    }
}
