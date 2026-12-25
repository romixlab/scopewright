//! What the items of a device's stream say to its readings.

use wire_weaver::observe::Observed;
use wire_weaver::stream::{Positioned, Run};

/// What an item of a device's stream says to its readings.
#[derive(Clone, Copy, Debug)]
pub enum Told<'a> {
    /// The bytes of an item as a plain stream gives them: with its time, where the stream is batched with one.
    Entry(&'a [u8]),
    /// The bytes of a value alone.
    Value(&'a [u8]),
    /// The link to the device went down.
    Away,
    /// The link is back.
    Back,
    /// The last item.
    Ended,
    /// Nothing a reading tells.
    Other,
}

/// An item of a stream opened by path.
pub trait StreamItem {
    /// What it says.
    fn told(&self) -> Told<'_>;
}

impl StreamItem for Vec<u8> {
    fn told(&self) -> Told<'_> {
        Told::Entry(self)
    }
}

impl StreamItem for Positioned<Vec<u8>> {
    fn told(&self) -> Told<'_> {
        match self {
            Self::Item { run: Run::Live, value, .. } => Told::Value(value),
            Self::Session(_) => Told::Back,
            Self::Disconnected => Told::Away,
            _ => Told::Other,
        }
    }
}

impl StreamItem for Observed {
    fn told(&self) -> Told<'_> {
        match self {
            Self::Value { value, .. } => Told::Value(value),
            Self::Resumed => Told::Back,
            Self::Disconnected => Told::Away,
            Self::Ended(_) => Told::Ended,
            _ => Told::Other,
        }
    }
}
