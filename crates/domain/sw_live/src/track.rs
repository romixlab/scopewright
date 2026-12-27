//! One open track: its values thinned and put in order, its gaps said.

use crate::items::FeederId;
use crate::pace::{Pace, Thinning, Verdict, nanos};
use crate::runs::Opened;
use std::sync::Arc;
use sw_capture::Tick;
use sw_capture::eventfull_store::{EventsWriter, LaneTrack, Refused, StoreError};
use ww_si::{Millis, Nanos};

/// How long an item may be without a writer before its next value stands behind a gap, or twice the time between two of its
/// values where that is longer.
const SILENCE_MAX: Nanos<i64> = Nanos::new(2_000_000_000);

/// The track of an item as it is written.
pub(crate) struct Track {
    pub lane: LaneTrack,
    /// The hash of the API it is described with.
    pub hash: Arc<[u8]>,
    writer: EventsWriter,
    /// Its value holds until the next one.
    holds: bool,
    thinning: Thinning,
    /// The feeder that wrote last.
    by: Option<FeederId>,
    /// Where the last value stands that came, kept or not.
    seen: Option<Tick>,
    /// Nothing is known from the last value to the next one.
    lost: bool,
}

/// One value of the feeder `by`, which gets one each `every`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Written<'a> {
    pub by: FeederId,
    pub every: Millis<u32>,
    pub at: Tick,
    pub bytes: &'a [u8],
}

impl Track {
    pub(crate) fn new(opened: Opened, hash: Arc<[u8]>, (pace, holds): (Pace, bool)) -> Self {
        let Opened { lane, writer, last } = opened;
        Self {
            lane,
            hash,
            writer,
            holds,
            // a late put would change what a held value is taken to be from then on, so it stays out
            thinning: Thinning::new((pace, !holds), last),
            by: None,
            seen: last,
            lost: last.is_some(),
        }
    }

    /// Where its newest value stands.
    pub(crate) fn newest(&self) -> Option<Tick> {
        self.thinning.newest()
    }

    /// Writes `value`, or passes it over: one that comes too soon, or late with no place left.
    pub(crate) fn write(&mut self, value: Written<'_>) -> Result<(), StoreError> {
        let Written { by, every, at, bytes } = value;
        if self.by != Some(by) {
            self.taken_over(by, every, at)?;
        }
        self.seen = self.seen.max(Some(at));
        if self.thinning.take(at, every) == Verdict::Drop {
            return Ok(());
        }
        if self.lost {
            // a held value's gap ends with the next write by itself
            if !self.holds {
                self.writer.gap(at)?;
            }
            self.lost = false;
        }
        match self.writer.push(at, at, 0, bytes) {
            // a late value whose place a gap took meanwhile, or one larger than a track takes
            Err(StoreError::Refused(Refused::BadItem { .. })) => Ok(()),
            written => written,
        }
    }

    /// Leaves a gap from the last value on, or from `from` where that is later; once more changes nothing.
    pub(crate) fn lose(&mut self, from: Option<Tick>) -> Result<(), StoreError> {
        if self.lost || self.newest().is_none() {
            return Ok(());
        }
        self.lost = true;
        self.thinning.cut();
        if self.holds {
            let after = self.seen.map(|seen| Tick(seen.0.saturating_add(1)));
            if let Some(from) = after.max(from) {
                self.writer.gap_from(from)?;
            }
        }
        Ok(())
    }

    /// The feeder `by` writes from now on, its first value at `at`.
    fn taken_over(&mut self, by: FeederId, every: Millis<u32>, at: Tick) -> Result<(), StoreError> {
        let first = self.by.replace(by).is_none();
        if first {
            return Ok(());
        }
        let silence = self.seen.map_or(0, |seen| at.0.saturating_sub(seen.0));
        if silence > SILENCE_MAX.get().max(nanos(every).get().saturating_mul(2)) {
            self.lose(None)?;
        }
        self.thinning.taken_over(every);
        Ok(())
    }
}
