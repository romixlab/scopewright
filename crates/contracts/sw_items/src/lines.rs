//! What a decoder of logic lines says of its input (DEC-8): items of a track of notes beside what it decoded.
//!
//! A note hides nothing: the lanes show every recorded pulse, and each decoded word says for itself whether one was taken
//! out inside it.

use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::LineNote`.
pub const LINE_NOTE_PATH: &str = "LineNote";
/// Longest name of a line, in bytes.
pub const LINE_NAME_MAX: usize = 16;

/// A note on the lines a decoder read, over the time it holds for.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LineNote<'i> {
    /// Where that begins, from the session's zero.
    pub start: Nanos<i64>,
    /// Where it ends; never before `start`.
    pub end: Nanos<i64>,
    /// What it says.
    pub what: LineNoteWhat<'i>,
}

/// What a note on lines says.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum LineNoteWhat<'i> {
    /// Pulses too short for the filter of a line were taken out before it was decoded.
    TakenOut {
        /// The line, as the decoder names it: `sck`.
        line: MaxLen<&'i str, LINE_NAME_MAX>,
        /// How many.
        pulses: Count<Item, u64>,
        /// The filter: the shortest pulse that counts.
        shortest: Nanos<u64>,
    },
    /// The lines were sampled too slowly for their signal, so what was decoded may be wrong.
    TooSlow {
        /// The time from one sample to the next.
        sample: Nanos<u64>,
        /// The usual time of one bit, or of half a clock period.
        bit: Nanos<u64>,
    },
    /// The filter that was set is no longer than a sample, so it can take nothing out.
    FilterIdle {
        /// The filter: the shortest pulse that counts.
        shortest: Nanos<u64>,
        /// The time from one sample to the next.
        sample: Nanos<u64>,
    },
    /// Words were left out of what was decoded, as a level inside them is not known. None of their bits is guessed.
    NotRead {
        /// The line, as the decoder names it: `rx`.
        line: MaxLen<&'i str, LINE_NAME_MAX>,
        /// How many.
        words: Count<Item, u64>,
    },
}
