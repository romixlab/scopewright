//! Digital channels between their changes: each level held until the next one, sample by sample.

use super::csv::Level;
use crate::lane::Lane;
use eventfull_reader_module::{Recording, Result as ReadResult};
use sw_capture::Tick;
use ww_si::units::Sample;
use ww_si::{Count, Index};

/// The levels that are written at once.
const LEVELS: usize = 256 << 10;

/// Writes the samples of a lane from the levels its channels have.
#[derive(Debug)]
pub(super) struct Fill {
    /// The level of each channel; `None` where none is known.
    levels: Option<Vec<bool>>,
    waiting: Vec<bool>,
    /// The samples since the last start.
    filled: u64,
    /// The samples of channels that were not known alone, shown as low.
    guessed: u64,
}

impl Fill {
    /// A lane of channels with these first `levels`.
    pub(super) fn new(levels: Vec<bool>) -> Self {
        Self { levels: Some(levels), waiting: Vec::new(), filled: 0, guessed: 0 }
    }

    /// Changes with levels that are not known, while that of another channel is.
    pub(super) fn guessed(&self) -> u64 {
        self.guessed
    }

    /// The one channel of the lane has the other level from here on.
    pub(super) fn turn(&mut self) {
        self.levels.iter_mut().flatten().for_each(|level| *level = !*level);
    }

    /// The channels have `levels` from here on. Where none of them is known, samples are missing.
    pub(super) fn set(&mut self, levels: &[Level]) {
        let known = levels.iter().flatten().count();
        self.guessed += u64::from(known > 0 && known < levels.len());
        self.levels = (known > 0).then(|| levels.iter().map(|level| level.unwrap_or(false)).collect());
    }

    /// Holds the levels up to sample `until`, which is counted from the last start.
    pub(super) async fn hold(&mut self, out: &mut Recording<'_>, until: Index<Sample, u64>) -> ReadResult<()> {
        let mut left = until.get().saturating_sub(self.filled);
        self.filled += left;
        let Some(levels) = &self.levels else {
            Self::flush(&mut self.waiting, out).await?;
            return Lane::lose(out, Count::new(left)).await;
        };
        while left > 0 {
            let room = LEVELS.saturating_sub(self.waiting.len()).div_ceil(levels.len().max(1));
            let now = left.min(room as u64);
            // at most the levels written at once
            (0..now).for_each(|_| self.waiting.extend_from_slice(levels));
            left -= now;
            if self.waiting.len() >= LEVELS {
                Self::flush(&mut self.waiting, out).await?;
            }
        }
        Ok(())
    }

    /// Goes on at `at` where that is given, and counts samples from here.
    pub(super) async fn start(&mut self, out: &mut Recording<'_>, at: Option<Tick>) -> ReadResult<()> {
        Self::flush(&mut self.waiting, out).await?;
        self.filled = 0;
        match at {
            Some(at) => Lane::start(out, at).await,
            None => Ok(()),
        }
    }

    /// Writes what is left.
    pub(super) async fn finish(mut self, out: &mut Recording<'_>) -> ReadResult<()> {
        Self::flush(&mut self.waiting, out).await
    }

    async fn flush(waiting: &mut Vec<bool>, out: &mut Recording<'_>) -> ReadResult<()> {
        if !waiting.is_empty() {
            Lane::push(out, waiting).await?;
            waiting.clear();
        }
        Ok(())
    }
}
