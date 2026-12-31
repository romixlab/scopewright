//! One SPI transfer (SPI-1): a span item of an SPI track, from chip select asserted to released.
//!
//! The same item holds a transfer decoded from logic lines, one a device's monitor saw and one the app sent, so whoever
//! shows, filters or exports SPI knows one type. What only one of these can tell is optional.

#[cfg(feature = "std")]
pub use crate::spi_text::BitsError;
use ww_api::prelude::*;
use ww_si::units::Bit;
use ww_si::{Count, Nanos};

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::SpiTransfer`.
pub const SPI_TRANSFER_PATH: &str = "SpiTransfer";
/// The label of the SPI track of a device's bus, which adds the dimensions [DEVICE_DIMENSION](crate::i2c::DEVICE_DIMENSION)
/// and [BUS_DIMENSION](crate::i2c::BUS_DIMENSION), as an I2C track does.
pub const SPI_LABEL: &str = "SPI";

/// Most words of one item. A longer transfer goes on in the next item ([SpiPart]).
pub const SPI_WORDS_MAX: usize = 512;
/// Longest word.
pub const SPI_WORD_BITS_MAX: Count<Bit, u8> = Count::new(32);
/// Longest error text of a transfer the bus did not do, in bytes.
pub const SPI_ERROR_MAX: usize = 128;

/// One SPI transfer, or a part of a long one.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SpiTransfer<'i> {
    /// When it began, from the session's zero: chip select asserted, or the first clock edge without one.
    pub start: Nanos<i64>,
    /// When it ended, from the session's zero; never before `start`.
    pub end: Nanos<i64>,
    /// Bits of a whole word, from 1 to [SPI_WORD_BITS_MAX].
    pub word: Count<Bit, u8>,
    /// Where it comes from.
    pub origin: SpiOrigin,
    /// Which part of the transfer the item holds.
    pub part: SpiPart,
    /// How it ended.
    pub outcome: SpiOutcome<'i>,
    /// Its words in the order of the bus.
    pub words: MaxLen<RefVec<'i, SpiWord>, SPI_WORDS_MAX>,
}

/// Where a transfer comes from.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SpiOrigin {
    /// Decoded from logic lines.
    Lines,
    /// Seen by the monitor of a device.
    Monitor,
    /// Sent by the app.
    Sent,
}

/// Which part of a transfer an item holds.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SpiPart {
    /// All of it.
    Whole,
    /// Its begin; the next item goes on.
    First,
    /// A part between.
    Middle,
    /// Its end.
    Last,
}

/// How a transfer ended.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum SpiOutcome<'i> {
    /// Chip select was released, or the bus did all of it.
    Done,
    /// The device holds no more of it: its rest is not known.
    Cut,
    /// The recording has a gap or an end inside it, or its chip select became unknown.
    Lost,
    /// The bus did not do it, with this error.
    Failed {
        /// The error's text.
        error: MaxLen<&'i str, SPI_ERROR_MAX>,
    },
}

/// One word on the bus, both ways at once.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SpiWord {
    /// When it was on the bus; `None` where the source tells the time of the whole transfer alone.
    pub time: Option<SpiWordTime>,
    /// How many of its bits were clocked. Fewer than [SpiTransfer::word] is an unfinished word.
    pub clocked: Count<Bit, u8>,
    /// A pulse too short for the line's filter was taken out inside it.
    pub glitched: bool,
    /// What the controller sent; `None` where that line was not watched.
    pub mosi: Option<SpiBits>,
    /// What the chip sent; `None` where that line was not watched.
    pub miso: Option<SpiBits>,
}

/// When a word was on the bus.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SpiWordTime {
    /// From the start of the item to the clock edge its first bit was read at.
    pub after: Nanos<u64>,
    /// From there to the edge its last bit was read at.
    pub lasts: Nanos<u64>,
}

/// The bits of a word on one line, its number as the chip reads it: the bit order of the bus is undone.
///
/// An unfinished word has its clocked bits at the places they have in a whole one, the others 0 in both fields.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SpiBits {
    /// The bits; 0 where `unknown` is 1.
    pub value: u32,
    /// 1 for each clocked bit whose level was not known.
    pub unknown: u32,
}

impl SpiBits {
    /// Bits that are all known.
    #[must_use]
    pub const fn known(value: u32) -> Self {
        Self { value, unknown: 0 }
    }
}
