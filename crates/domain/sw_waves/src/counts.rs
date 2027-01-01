//! What the reading of changes says of itself, in files of every format.

use crate::signals::count;
use crate::time::{Stop, TooLong};
use ww_si::Count;
use ww_si::units::Item;

/// Why the reading of changes came to a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// It wants the next piece of the file.
    Piece,
    /// What it read is to be taken first.
    Full,
    /// There is nothing more to read.
    End,
}

/// What was not as it should be.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    /// Words that say nothing here.
    pub damaged: Count<Item, u64>,
    /// Changes of signals that the file does not define.
    pub unknown: Count<Item, u64>,
    /// Times before the one that came last.
    pub back: Count<Item, u64>,
    /// Values of another kind than their signal has.
    pub other_kind: Count<Item, u64>,
    /// Real numbers that are infinite or none.
    pub not_finite: Count<Item, u64>,
    /// Values with more bits than their signal, and texts that are too long.
    pub cut: Count<Item, u64>,
    /// Values with strengths, of an extended VCD file.
    pub strengths: Count<Item, u64>,
    /// Whole numbers that a real number cannot hold exactly.
    pub inexact: Count<Item, u64>,
    /// Pauses in which the simulation wrote no values.
    pub pauses: Count<Item, u64>,
    /// The file is damaged in the midst of its changes, and is read up to there.
    pub is_broken: bool,
    /// The file ends in the midst of something.
    pub is_cut: bool,
    /// The file has times past the end of the timeline, and is read up to them.
    pub is_past: bool,
    /// Its times are too fine for its length, so it is refused.
    pub too_long: Option<TooLong>,
}

impl Counts {
    /// Counts why a time was not gone to.
    pub(crate) fn stopped(&mut self, stop: Stop) {
        match stop {
            Stop::Back => count(&mut self.back),
            Stop::Past => self.is_past = true,
            Stop::TooLong(too_long) => self.too_long = Some(too_long),
        }
    }

    /// Whether nothing behind a time that was not gone to can be read.
    pub(crate) fn is_over(&self) -> bool {
        self.is_past || self.too_long.is_some()
    }
}
