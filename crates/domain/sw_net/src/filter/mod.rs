//! Display filters: an expression over the fields of a packet, with the names people know from Wireshark.
//!
//! [Filter::parse] reads the text, [Filter::passes] tells whether a frame passes. A field that a packet does not have
//! passes no comparison. A name several fields share, as `udp.port`, passes `==` where any of them is equal, and `!=` where
//! none is.
//!
//! This version reads one comparison of a number or a flag, or one name alone, which passes where the packet has it.
// TODO(NET-5): and, or, not and parentheses; addresses, networks and bytes; sets, ranges and contains

mod parse;

use crate::input;
use core::cmp::Ordering;
use sw_dissect::{Dissector, FRAME_KEPT, FRAME_LENGTH, FRAME_NUMBER, Field, Place, Sink, Value, dissect};
use sw_items::net::Frame;
use ww_si::Bytes;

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
}

/// What a packet has to be.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Test {
    /// It has the layer or the field of this name; of a flag, one that is set.
    Has(String),
    /// Its field of this name compares so with a number.
    Is(String, Compare, u64),
}

/// How two numbers compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compare {
    Equal,
    Unequal,
    Less,
    Greater,
    AtMost,
    AtLeast,
}

impl Compare {
    /// Whether numbers that stand as `order` to the number of the test pass.
    fn takes(self, order: Ordering) -> bool {
        match self {
            Self::Equal => order.is_eq(),
            Self::Unequal => order.is_ne(),
            Self::Less => order.is_lt(),
            Self::Greater => order.is_gt(),
            Self::AtMost => order.is_le(),
            Self::AtLeast => order.is_ge(),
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
        Ok(Self { test: parse::test(text)? })
    }

    /// Whether `frame` passes.
    pub fn passes(&self, frame: &Frame<'_>) -> bool {
        let Some(test) = &self.test else { return true };
        let name = match test {
            Test::Has(name) | Test::Is(name, ..) => name,
        };
        let mut found = Found { name, has: name == "frame", values: Vec::new() };
        let of_frame = [
            (&FRAME_NUMBER, frame.number.get()),
            (&FRAME_LENGTH, frame.length.get().into()),
            (&FRAME_KEPT, frame.data.len() as u64),
        ];
        for (field, value) in of_frame {
            found.take(field, value);
        }
        dissect(input(frame), &mut found);
        match test {
            Test::Has(_) => found.has || found.values.iter().any(|value| *value != 0),
            // a name of several fields is unequal where all of them are
            Test::Is(_, Compare::Unequal, number) => !found.values.is_empty() && !found.values.contains(number),
            Test::Is(_, compare, number) => found.values.iter().any(|value| compare.takes(value.cmp(number))),
        }
    }
}

/// What a packet has of the name a test asks for.
struct Found<'n> {
    name: &'n str,
    /// The layer, or a field that is no flag.
    has: bool,
    /// The numbers of its fields; a flag is 1 or 0.
    values: Vec<u64>,
}

impl Found<'_> {
    fn take(&mut self, field: &Field, value: u64) {
        if field.is_called(self.name) {
            self.has = true;
            self.values.push(value);
        }
    }
}

impl Sink for Found<'_> {
    fn enter(&mut self, dissector: &'static Dissector, _: usize) {
        self.has |= dissector.name == self.name;
    }

    fn field(&mut self, field: &'static Field, _: Place, value: Value<'_>) {
        if !field.is_called(self.name) {
            return;
        }
        match value {
            Value::Number(number) => self.take(field, number),
            Value::Flag(set) => self.values.push(set.into()),
            _ => self.has = true,
        }
    }
}
