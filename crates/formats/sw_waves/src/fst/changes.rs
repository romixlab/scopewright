//! The changes of a file, block after block.

use super::file::{Failure, File, Store};
use super::head::{Block, FstError, Head};
use super::part::{Part, Taken};
use super::waves::Wanted;
use crate::counts::{Counts, Pause};
use crate::keep::Keep;
use crate::signals::{Signals, count};
use crate::time::Times;
use ww_si::{Bytes, Count};

/// Reads the changes.
#[derive(Debug)]
pub struct Changes {
    store: Store,
    /// The blocks that are not read.
    blocks: std::vec::IntoIter<Block>,
    taken: Taken,
    /// The block that is read.
    part: Option<Part>,
    /// Whether the values at the start of the next block are needed, as those before it are not known.
    is_new: bool,
    /// Where that block begins.
    at: u64,
    /// The time that was gone to last, as the file counts it.
    time: u64,
    times: Times,
    counts: Counts,
}

impl Changes {
    /// Reads the changes of the signals that `head` takes in.
    pub fn new(head: Head) -> Self {
        let wanted = wanted(head.signals(), &head.widths);
        let times = Times::new(head.step());
        let Head { store, blocks, widths, is_big, is_cut, pauses, .. } = head;
        Self {
            store,
            blocks: blocks.into_iter(),
            taken: Taken { wanted, widths, is_big },
            part: None,
            is_new: true,
            at: 0,
            time: 0,
            times,
            counts: Counts { is_cut, pauses, ..Counts::default() },
        }
    }

    /// Reads the next block out of `file`, once [Self::read] wants it. A damaged one is counted and passed over.
    ///
    /// # Errors
    ///
    /// The bytes do not come, or there is no room for the changes of a block.
    pub async fn load<F: File>(&mut self, file: &mut F) -> Result<(), Failure<F::Error>> {
        let Some(block) = self.blocks.next() else { return Ok(()) };
        self.at = block.at;
        let part = Part::load((file, &self.store), block, (&self.taken, self.is_new), &mut self.counts).await;
        self.part = match part {
            Ok(part) => Some(part),
            Err(Failure::Format(FstError::Damaged(_))) => {
                count(&mut self.counts.damaged);
                None
            }
            Err(error) => return Err(error),
        };
        self.is_new = self.part.is_none();
        Ok(())
    }

    /// Hands the changes of the block to `keep`, until that is full or the block is read.
    pub fn read(&mut self, keep: &mut impl Keep) -> Pause {
        while !self.counts.is_over() {
            if keep.is_full() {
                return Pause::Full;
            }
            let Some(part) = &mut self.part else {
                if self.blocks.len() == 0 {
                    break;
                }
                return Pause::Piece;
            };
            if !part.first.is_empty() {
                let (start, first) = (part.start, core::mem::take(&mut part.first));
                self.go(start);
                if !self.counts.is_over() {
                    first.iter().for_each(|(signal, value)| keep.change(*signal, self.times.now(), value));
                }
            } else if let Some((time, change)) = part.next(self.taken.is_big, &mut self.counts) {
                self.go(time);
                if let Some((signal, value)) = change
                    && !self.counts.is_over()
                {
                    keep.change(signal, self.times.now(), &value);
                }
            } else {
                let end = part.end();
                self.part = None;
                self.go(end);
            }
        }
        keep.end(self.times.now());
        Pause::End
    }

    /// Goes to the `time` of the file.
    fn go(&mut self, time: u64) {
        if time != self.time {
            self.time = time;
            if let Err(stop) = self.times.go(Count::new(time)) {
                self.counts.stopped(stop);
            }
        }
    }

    /// How much of the file is read, where it is not packed as a whole.
    pub fn at(&self) -> Bytes<u64> {
        Bytes::new(self.at)
    }

    /// How large the file is, unpacked where it was packed as a whole.
    pub fn size(&self) -> Bytes<u64> {
        self.store.size()
    }

    /// What was not as it should be so far.
    pub fn counts(&self) -> &Counts {
        &self.counts
    }
}

/// The `signals` that are taken in, by the places of their `widths`.
fn wanted(signals: &Signals, widths: &[u32]) -> Vec<Wanted> {
    let wanted = signals.codes().filter_map(|(code, signal)| {
        let place = u32::from_be_bytes(code.try_into().ok()?);
        let (kind, width) = (signals.taken().get(signal)?.kind, *widths.get(place as usize)?);
        Some(Wanted { place, signal, kind, width })
    });
    wanted.collect()
}
