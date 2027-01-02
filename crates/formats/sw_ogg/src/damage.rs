//! What of a file was left out.

use exact_units::units::Item;
use exact_units::{Bytes, Count};

/// What of a file was left out so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Damage {
    /// Bytes that belong to no good page.
    pub skipped: Bytes<u64>,
    /// Places where packets are missing or do not decode.
    pub losses: Count<Item, u64>,
    /// The file ends without the mark of its last page: it was cut, or its recorder never ended it.
    pub is_cut: bool,
    /// Another sound follows the one read.
    pub has_more: bool,
}

impl Damage {
    /// Whether parts between the first and the last sample are missing.
    pub fn has_holes(&self) -> bool {
        self.skipped.get() > 0 || self.losses.get() > 0
    }

    /// Counts one more place where packets are missing.
    pub(crate) fn lose(&mut self) {
        self.losses = Count::new(self.losses.get().saturating_add(1));
    }
}
