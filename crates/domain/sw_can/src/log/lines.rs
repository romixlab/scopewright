//! The lines of a text log, cut from the pieces it is read in, and what is told of those that do not read.

use super::{LINE_MAX, LineFault};
use ww_si::units::Line;
use ww_si::{Count, Index};

/// Most lines told one by one of those that do not read; the rest are counted.
pub const TOLD_MAX: Count<Line, u64> = Count::new(20);
/// Bytes kept of a line that lies in two pieces: one more than any line that reads has, so its reader still refuses it.
const KEPT_MAX: usize = LINE_MAX.get() as usize + 1;

/// Cuts a file into its lines, whatever pieces it comes in.
#[derive(Debug, Clone, Default)]
pub struct LineCutter {
    /// The start of the line whose end has not come.
    begun: Vec<u8>,
    /// How many lines ended.
    ended: u64,
}

impl LineCutter {
    /// Gives `each` line that ends in `piece`, the next of the file, with its number and without its line feed. One that
    /// began in an earlier piece and is longer than [LINE_MAX] comes cut to a byte more than that.
    pub fn feed(&mut self, piece: &[u8], mut each: impl FnMut(Index<Line, u64>, &[u8])) {
        for part in piece.split_inclusive(|byte| *byte == b'\n') {
            let Some(end) = part.strip_suffix(b"\n") else {
                self.begin(part);
                return;
            };
            let number = Index::new(self.ended);
            if self.begun.is_empty() {
                each(number, end);
            } else {
                self.begin(end);
                each(number, &self.begun);
                self.begun.clear();
            }
            self.ended = self.ended.saturating_add(1);
        }
    }

    /// Gives `each` the last line, where the file ends without a line feed.
    pub fn end(&mut self, mut each: impl FnMut(Index<Line, u64>, &[u8])) {
        if !self.begun.is_empty() {
            each(Index::new(self.ended), &self.begun);
            self.begun.clear();
            self.ended = self.ended.saturating_add(1);
        }
    }

    /// Keeps `part` of the line that has not ended, as far as there is room.
    fn begin(&mut self, part: &[u8]) {
        let room = KEPT_MAX.saturating_sub(self.begun.len());
        self.begun.extend_from_slice(part.get(..room).unwrap_or(part));
    }
}

/// The lines of a log that do not read: the first [TOLD_MAX] by their numbers, the rest counted.
#[derive(Debug, Clone, Default)]
pub struct LostLines {
    told: Vec<String>,
    lost: u64,
}

impl LostLines {
    /// The line `number`, 0 the first, does not read because of `fault`.
    pub fn add(&mut self, number: Index<Line, u64>, fault: LineFault) {
        if self.lost < TOLD_MAX.get() {
            // a person counts lines from 1, as an editor does
            let line = number.get().saturating_add(1);
            self.told.push(format!("Line {line} is left out: {fault}."));
        }
        self.lost = self.lost.saturating_add(1);
    }

    /// A sentence for each line told, and one that counts the rest.
    #[must_use]
    pub fn sentences(self) -> Vec<String> {
        let mut told = self.told;
        let rest = self.lost.saturating_sub(TOLD_MAX.get());
        if rest > 0 {
            told.push(format!("After those, {rest} lines are left out too, as they do not read."));
        }
        told
    }
}
