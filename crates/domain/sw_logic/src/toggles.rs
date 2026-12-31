//! The transitions of a capture's channels, joined into levels sample by sample.

use crate::ChunkFault;
use std::collections::VecDeque;
use ww_logic_analyzer::{Level, MAX_EDGES, TransitionsChunkOwned};
use ww_si::units::{Channel, Sample};
use ww_si::{Count, Index};

/// Most samples given at once, so that a quiet stretch does not fill the memory.
const WINDOW_MAX: u32 = 4096;

/// One channel, from the next sample to give on.
#[derive(Debug, Clone, Default)]
struct Toggling {
    is_high: bool,
    edges: VecDeque<u32>,
    /// The sample up to which it is known.
    to: u32,
}

/// The channels of a capture read by their transitions: [Toggles::wanted] says what to read next, [Toggles::take] takes it
/// and [Toggles::levels] gives what is known of all channels.
#[derive(Debug, Clone)]
pub struct Toggles {
    channels: Vec<Toggling>,
    /// The next sample to give.
    next: u32,
    samples: Count<Sample, u32>,
}

impl Toggles {
    /// The transitions of `samples` samples of so many `channels`.
    #[must_use]
    pub fn new(channels: usize, samples: Count<Sample, u32>) -> Self {
        Self { channels: vec![Toggling::default(); channels], next: 0, samples }
    }

    /// The channel to read, by its place in the capture, and the sample to read it from; `None` while levels are to be given
    /// first, and once all are.
    #[must_use]
    pub fn wanted(&self) -> Option<(Index<Channel, u8>, Index<Sample, u32>)> {
        if self.next >= self.samples.get() {
            return None;
        }
        let at = self.channels.iter().position(|channel| channel.to <= self.next)?;
        Some((Index::new(u8::try_from(at).ok()?), Index::new(self.next)))
    }

    /// Takes `chunk`, the answer to what is [wanted](Self::wanted).
    ///
    /// # Errors
    ///
    /// [ChunkFault] when it does not answer that; nothing is taken then.
    pub fn take(&mut self, chunk: &TransitionsChunkOwned) -> Result<(), ChunkFault> {
        let (channel, from) = self.wanted().ok_or(ChunkFault::Empty)?;
        if chunk.channel != channel {
            return Err(ChunkFault::Channel { asked: channel, got: chunk.channel });
        }
        if chunk.from != from {
            return Err(ChunkFault::Begins { asked: from, got: chunk.from });
        }
        let to = chunk.scanned_to.get();
        if to <= from.get() {
            return Err(ChunkFault::Empty);
        }
        if to > self.samples.get() {
            return Err(ChunkFault::Past { to: chunk.scanned_to });
        }
        let is_high = match chunk.level {
            Level::High => true,
            Level::Low => false,
        };
        let edges = edges_of(chunk)?;
        if let Some(held) = self.channels.get_mut(usize::from(channel.get())) {
            *held = Toggling { is_high, edges, to };
        }
        Ok(())
    }

    /// Puts the levels known of all channels into `levels`, all channels of one sample before those of the next, and
    /// returns the sample after the last given. Nothing is put while a channel is [wanted](Self::wanted).
    pub fn levels(&mut self, levels: &mut Vec<bool>) -> Index<Sample, u32> {
        let known = self.channels.iter().map(|channel| channel.to).min().unwrap_or(self.samples.get());
        let to = known.min(self.next.saturating_add(WINDOW_MAX));
        for sample in self.next..to {
            for channel in &mut self.channels {
                if channel.edges.front() == Some(&sample) {
                    channel.edges.pop_front();
                    channel.is_high = !channel.is_high;
                }
                levels.push(channel.is_high);
            }
        }
        self.next = self.next.max(to);
        Index::new(self.next)
    }
}

/// The samples at which the level changes, each checked to lie after the one before and inside `chunk`.
fn edges_of(chunk: &TransitionsChunkOwned) -> Result<VecDeque<u32>, ChunkFault> {
    let mut edges = VecDeque::with_capacity(chunk.edges.len().min(MAX_EDGES));
    // the level at the first sample is stated, so no edge lies there
    let mut last = chunk.from;
    for edge in chunk.edges.iter() {
        if *edge <= last || *edge >= chunk.scanned_to {
            return Err(ChunkFault::Edge { at: *edge });
        }
        last = *edge;
        edges.push_back(last.get());
    }
    Ok(edges)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(channel: u8, is_high: bool, (from, to): (u32, u32), edges: &[u32]) -> TransitionsChunkOwned {
        TransitionsChunkOwned {
            channel: Index::new(channel),
            level: if is_high { Level::High } else { Level::Low },
            from: Index::new(from),
            scanned_to: Index::new(to),
            edges: edges.iter().map(|at| Index::new(*at)).collect(),
        }
    }

    #[test]
    fn channels_known_to_different_samples_are_joined() {
        let mut toggles = Toggles::new(2, Count::new(8));
        let mut levels = Vec::new();
        assert_eq!(toggles.wanted(), Some((Index::new(0), Index::new(0))));
        toggles.take(&chunk(0, false, (0, 8), &[2, 3])).unwrap();
        toggles.take(&chunk(1, true, (0, 5), &[4])).unwrap();
        assert_eq!(toggles.wanted(), None, "both are known from sample 0 on");
        assert_eq!(toggles.levels(&mut levels).get(), 5);
        assert_eq!(toggles.wanted(), Some((Index::new(1), Index::new(5))), "the first one is known to the end");
        toggles.take(&chunk(1, false, (5, 8), &[7])).unwrap();
        assert_eq!(toggles.levels(&mut levels).get(), 8);
        assert_eq!(toggles.wanted(), None);
        let row = |channel: usize| levels.iter().skip(channel).step_by(2).map(|high| u8::from(*high)).collect::<Vec<_>>();
        assert_eq!((row(0), row(1)), (vec![0, 0, 1, 0, 0, 0, 0, 0], vec![1, 1, 1, 1, 0, 0, 0, 1]));
    }

    #[test]
    fn a_long_quiet_capture_comes_in_windows() {
        let mut toggles = Toggles::new(1, Count::new(u32::MAX));
        toggles.take(&chunk(0, true, (0, u32::MAX), &[])).unwrap();
        let mut levels = Vec::new();
        assert_eq!(toggles.levels(&mut levels).get(), WINDOW_MAX);
        assert!(levels.len() == WINDOW_MAX as usize && levels.iter().all(|high| *high));
    }

    #[test]
    fn a_chunk_that_does_not_answer_is_refused() {
        let toggles = Toggles::new(2, Count::new(8));
        let of = |chunk: TransitionsChunkOwned| toggles.clone().take(&chunk).expect_err("a fault");
        assert_eq!(of(chunk(1, true, (0, 8), &[])), ChunkFault::Channel { asked: Index::new(0), got: Index::new(1) });
        assert_eq!(of(chunk(0, true, (1, 8), &[])), ChunkFault::Begins { asked: Index::new(0), got: Index::new(1) });
        assert_eq!(of(chunk(0, true, (0, 0), &[])), ChunkFault::Empty);
        assert_eq!(of(chunk(0, true, (0, 9), &[])), ChunkFault::Past { to: Index::new(9) });
        for edges in [&[0][..], &[3, 3], &[4, 2], &[8]] {
            assert!(matches!(of(chunk(0, true, (0, 8), edges)), ChunkFault::Edge { .. }), "{edges:?}");
        }
    }
}
