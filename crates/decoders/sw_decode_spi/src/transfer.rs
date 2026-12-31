//! A transfer in the making: its words, and the items they are written as.

use crate::TRANSFERS;
use alloc::vec;
use alloc::vec::Vec;
use sw_decode_api::{Output, Span};
use sw_items::spi::{SPI_WORDS_MAX, SpiBits, SpiOrigin, SpiOutcome, SpiPart, SpiTransfer, SpiWord, SpiWordTime};
use sw_lines::TimeBase;
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Bit;

/// Longest item in bytes: the words with everything they can have, and what stands before them.
const ITEM_MAX: usize = SPI_WORDS_MAX * 48 + 256;

/// How the bits of a word lie on the wire.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WordShape {
    pub(crate) bits: Count<Bit, u8>,
    pub(crate) lsb_first: bool,
}

/// One bit read: what each line said, the inner `None` for a level not known, the outer for a line that is missing.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BitRead {
    pub(crate) at: i64,
    pub(crate) mosi: Option<Option<bool>>,
    pub(crate) miso: Option<Option<bool>>,
}

/// A word in the making, or done, its times as ticks.
#[derive(Debug, Clone, Copy)]
struct Word {
    first: i64,
    last: i64,
    clocked: u8,
    glitched: bool,
    mosi: Option<SpiBits>,
    miso: Option<SpiBits>,
}

/// A transfer in the making.
#[derive(Debug, Clone)]
pub(crate) struct Transfer {
    /// Where the item begins, as a tick.
    start: i64,
    /// Whether an item before this one, or a time nobody recorded, holds the begin.
    goes_on: bool,
    words: Vec<Word>,
    open: Option<Word>,
    /// A pulse was taken out since the last word was done.
    glitched: bool,
}

/// `bits` with the bit `level` at `place`.
fn with_bit(bits: SpiBits, place: u32, level: Option<bool>) -> SpiBits {
    let bit = 1_u32.checked_shl(place).unwrap_or(0);
    match level {
        Some(true) => SpiBits { value: bits.value | bit, ..bits },
        Some(false) => bits,
        None => SpiBits { unknown: bits.unknown | bit, ..bits },
    }
}

impl Transfer {
    /// One that begins at `start`; it `goes_on` when its begin was not recorded.
    pub(crate) fn new(start: i64, goes_on: bool) -> Self {
        Self { start, goes_on, words: Vec::new(), open: None, glitched: false }
    }

    /// A pulse was taken out of one of its lines.
    pub(crate) fn glitch(&mut self) {
        match &mut self.open {
            Some(word) => word.glitched = true,
            None => self.glitched = true,
        }
    }

    /// The last clock edge that a bit was read at.
    pub(crate) fn last_edge(&self) -> Option<i64> {
        self.open.as_ref().or(self.words.last()).map(|word| word.last)
    }

    /// Takes the next bit. An item full of words is written before another word begins.
    pub(crate) fn bit(&mut self, read: BitRead, (shape, base): (WordShape, &TimeBase), out: &mut dyn Output) {
        if self.open.is_none() && self.words.len() >= SPI_WORDS_MAX {
            let part = if self.goes_on { SpiPart::Middle } else { SpiPart::First };
            self.write((part, SpiOutcome::Done), read.at, (shape, base), out);
            self.words.clear();
            (self.start, self.goes_on) = (read.at, true);
        }
        let empty = SpiBits::known(0);
        let glitched = &mut self.glitched;
        let word = self.open.get_or_insert_with(|| Word {
            first: read.at,
            last: read.at,
            clocked: 0,
            glitched: core::mem::take(glitched),
            mosi: read.mosi.map(|_| empty),
            miso: read.miso.map(|_| empty),
        });
        let nth = u32::from(word.clocked);
        let place = if shape.lsb_first {
            nth
        } else {
            u32::from(shape.bits.get()).saturating_sub(nth + 1)
        };
        for (bits, level) in [(&mut word.mosi, read.mosi), (&mut word.miso, read.miso)] {
            if let (Some(bits), Some(level)) = (bits.as_mut(), level) {
                *bits = with_bit(*bits, place, level);
            }
        }
        word.clocked = word.clocked.saturating_add(1);
        word.last = read.at;
        if word.clocked >= shape.bits.get() {
            self.words.extend(self.open.take());
        }
    }

    /// Writes what is left of it, ended at `end` as `outcome` says. A word that was not finished is among its words.
    pub(crate) fn end(mut self, (end, outcome): (i64, SpiOutcome<'_>), of: (WordShape, &TimeBase), out: &mut dyn Output) {
        self.words.extend(self.open.take());
        let part = if self.goes_on { SpiPart::Last } else { SpiPart::Whole };
        self.write((part, outcome), end, of, out);
    }

    fn write(&self, (part, outcome): (SpiPart, SpiOutcome<'_>), end: i64, (shape, base): (WordShape, &TimeBase), out: &mut dyn Output) {
        let word = |word: &Word| SpiWord {
            time: Some(SpiWordTime {
                after: base.lasts(word.first.saturating_sub(self.start)),
                lasts: base.lasts(word.last.saturating_sub(word.first)),
            }),
            clocked: Count::new(word.clocked),
            glitched: word.glitched,
            mosi: word.mosi,
            miso: word.miso,
        };
        // the last word of a full item may have been finished after the item was full
        let words: Vec<SpiWord> = self.words.iter().map(word).collect();
        let (start, end) = (base.at(self.start), base.at(end.max(self.start)));
        let transfer = SpiTransfer {
            start,
            end,
            word: shape.bits,
            origin: SpiOrigin::Lines,
            part,
            outcome,
            words: MaxLen::new_unchecked(RefVec::Slice { slice: &words }),
        };
        let mut buffer = vec![0; ITEM_MAX];
        let item = transfer.to_ww_bytes(&mut buffer).expect("the buffer holds the longest transfer");
        out.put(&TRANSFERS.name, Span { start, end }, item);
    }
}
