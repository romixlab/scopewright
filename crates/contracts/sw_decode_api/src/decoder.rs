//! A decoder at work: items in, items out.

use alloc::borrow::ToOwned as _;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// When an item was: from the session's zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Its start.
    pub start: Nanos<i64>,
    /// Its end, never before the start; the start itself for an instant.
    pub end: Nanos<i64>,
}

impl Span {
    /// The instant `at`.
    pub const fn at(at: Nanos<i64>) -> Self {
        Self { start: at, end: at }
    }

    /// From the start of `self` to the end of `last`: of a message made of several items.
    pub fn until(self, last: Self) -> Self {
        Self { start: self.start, end: last.end.max(self.start) }
    }
}

/// An item of an input track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input<'a> {
    /// The name of the input it comes from, one of [About::inputs](crate::About::inputs).
    pub port: &'a str,
    /// When it was.
    pub span: Span,
    /// The item in shrink_wrap bytes, of the input's item type.
    pub item: &'a [u8],
}

/// Where a decoder puts what it decoded.
pub trait Output {
    /// Writes `item`, shrink_wrap bytes of the output's item type, onto the track of the output `port`, one of
    /// [About::outputs](crate::About::outputs). Items of one output come in the order of their starts.
    fn put(&mut self, port: &str, span: Span, item: &[u8]);

    /// Says that the value of the [held](crate::Shape::Held) output `port` is unknown from `at` on, up to its next item:
    /// frames were lost, so it may have changed. It is put as an item without bytes, which no item type has.
    fn unknown_from(&mut self, port: &str, at: Nanos<i64>) {
        self.put(port, Span::at(at), &[]);
    }
}

/// An item a decoder wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The output it is for.
    pub port: String,
    /// When it was.
    pub span: Span,
    /// The item in shrink_wrap bytes, of the output's item type.
    pub item: Vec<u8>,
}

/// Keeps what is written, in its order.
impl Output for Vec<Decoded> {
    fn put(&mut self, port: &str, span: Span, item: &[u8]) {
        self.push(Decoded { port: port.to_owned(), span, item: item.to_vec() });
    }
}

/// How far a decoder came with the items it was given at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    /// How many it took, from the first on: one at least, unless there were none.
    pub taken: Count<Item, u32>,
    /// How many of those are no item of the input's type.
    pub refused: Count<Item, u64>,
}

/// Reads items of tracks and makes items of others.
///
/// What it reads is what a wire carried, so any item can be wrong: a message it cannot read becomes an item that says
/// so, never a panic and never an end of the decoding.
pub trait Decoder: Send {
    /// Takes the next item. Those of all inputs come in the order of their starts.
    ///
    /// # Errors
    ///
    /// When the bytes are no item of the input's type; the host counts it and goes on.
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem>;

    /// Takes the first of `inputs`, one at least, and says how many; the host gives it the others again. A decoder in
    /// a process of its own takes many at once, as each trip there has its price. Any other takes one, as here.
    fn feed_many(&mut self, inputs: &[Input<'_>], out: &mut dyn Output) -> Taken {
        let Some(input) = inputs.first() else {
            return Taken { taken: Count::new(0), refused: Count::new(0) };
        };
        let refused = u64::from(self.feed(*input, out).is_err());
        Taken { taken: Count::new(1), refused: Count::new(refused) }
    }

    /// `lost` items of the input `port` are missing here: a message in the making is dropped or marked. `None` when
    /// nobody knows how many.
    fn gap(&mut self, port: &str, lost: Option<Count<Item, u64>>, out: &mut dyn Output);

    /// No more items come: a message in the making is written as it is.
    fn finish(&mut self, out: &mut dyn Output);

    /// Why the decoder stopped by itself, taken once: a script that failed or used up its limits. The host asks after
    /// each call, keeps what was put before, and feeds it no more. A decoder of a crate never stops.
    fn stopped(&mut self) -> Option<String> {
        None
    }
}

/// The bytes fed to a decoder are no item of the input's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAnItem;

impl fmt::Display for NotAnItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the bytes are no item of the input's type")
    }
}

impl core::error::Error for NotAnItem {}
