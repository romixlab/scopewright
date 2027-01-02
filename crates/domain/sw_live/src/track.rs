//! One open track: its values thinned and put in order, its gaps said.

use crate::items::FeederId;
use crate::pace::{Pace, Thinning, Verdict, nanos};
use crate::runs::Opened;
use std::sync::Arc;
use sw_capture::eventfull_store::{EventsWriter, LaneTrack, Refused, StoreError};
use sw_capture::{Tick, TickSpan};
use sw_delay::{Meter, Sample};
use sw_device_capture::Now;
use ww_si::{Millis, Nanos};

/// How long an item may be without a writer before its next value stands behind a gap, or twice the time between two of its
/// values where that is longer.
const SILENCE_MAX: Nanos<i64> = Nanos::new(2_000_000_000);
/// How far a value that stays the same is known at a time: each step wakes the windows that show it.
pub(crate) const HOLD_EVERY: Millis<u32> = Millis::new(100);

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
    /// Up to where the value is known: the last one that came, kept or not, or as far as it held since.
    known: Option<Tick>,
    /// Nothing is known from there to the next value.
    lost: bool,
    /// The last change since the newest kept value that was passed over: where it stands, and its bytes.
    passed_at: Option<Tick>,
    passed: Vec<u8>,
    /// Measures how far it is behind its device (REC-26).
    pub meter: Option<Meter>,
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
            known: last,
            lost: last.is_some(),
            passed_at: None,
            passed: Vec::new(),
            meter: None,
        }
    }

    /// Up to where the store may be told that it is written: every value that stands before is there or was passed over.
    pub(crate) fn known(&self) -> Option<Tick> {
        self.known
    }

    /// Where its newest value stands.
    pub(crate) fn newest(&self) -> Option<Tick> {
        self.thinning.newest()
    }

    /// Writes `value`, or passes it over: one that comes too soon, or late with no place left.
    pub(crate) fn write(&mut self, value: Written<'_>) -> Result<(), StoreError> {
        let Written { by, every, mut at, bytes } = value;
        if self.by != Some(by) {
            self.taken_over(by, every, at)?;
        }
        if let Some(start) = self.gap_start().filter(|start| at < *start) {
            // it was on its way already when the value was said to hold up to there; it may be the last for hours
            at = start;
        }
        if self.thinning.take(at, every) == Verdict::Drop {
            self.pass_over(at, bytes);
            return Ok(());
        }
        self.passed_at = self.passed_at.filter(|passed| at < *passed);
        self.put(at, bytes)
    }

    /// Notes the value at `at`, which came at `arrived` and was written just now, for the measure of the delay; one that was
    /// passed over is drawn by no frame. The device's time is placed so that the shortest way counts as none, so how long
    /// it took to the PC is not known.
    pub(crate) fn measure(&mut self, at: Tick, arrived: Tick, now: &Now) {
        let is_kept = self.newest() == Some(at);
        if let Some(meter) = self.meter.as_mut().filter(|meter| is_kept && meter.is_due(arrived)) {
            meter.take(Sample { taken: None, arrived, stored: now(), at });
        }
    }

    /// The device would have told a change of the value up to `now`, its writer getting one each `every`: the value holds
    /// up to there. Nothing in a gap.
    pub(crate) fn hold(&mut self, every: Millis<u32>, now: Tick) -> Result<(), StoreError> {
        if let Some(passed) = self.passed_at {
            if passed.0.saturating_add(nanos(every).get()) > now.0 {
                return Ok(());
            }
            self.settle()?;
        }
        if !self.lost && self.known.is_some_and(|known| known.0.saturating_add(nanos(HOLD_EVERY).get()) <= now.0) {
            self.known = Some(now);
        }
        Ok(())
    }

    /// Leaves a gap from where the value was known last, or from `from` where that is later; once more changes nothing.
    pub(crate) fn lose(&mut self, from: Option<Tick>) -> Result<(), StoreError> {
        self.settle()?;
        if self.lost || self.thinning.newest().is_none() {
            return Ok(());
        }
        self.known = self.known.max(from.map(|from| Tick(from.0.saturating_sub(1))));
        self.lost = true;
        self.thinning.cut();
        if self.holds
            && let Some(start) = self.gap_start()
        {
            self.writer.gap_from(start)?;
        }
        Ok(())
    }

    /// Whether [Self::hold] has more to do later: the value holds, or one passed over waits for its time.
    pub(crate) fn is_held(&self) -> bool {
        !self.lost || self.passed_at.is_some()
    }

    /// Where the gap it is in starts.
    fn gap_start(&self) -> Option<Tick> {
        let known = self.known.filter(|_| self.lost)?;
        Some(Tick(known.0.saturating_add(1)))
    }

    /// Notes that the value `bytes` at `at` was not kept.
    fn pass_over(&mut self, at: Tick, bytes: &[u8]) {
        if !self.lost {
            self.known = self.known.max(Some(at));
        }
        // the last of many changes at once is the one that holds from then on
        if self.thinning.newest() < Some(at) && self.passed_at <= Some(at) {
            self.passed_at = Some(at);
            self.passed.clear();
            self.passed.extend_from_slice(bytes);
        }
    }

    /// Writes the change that was passed over last, if no later one was kept.
    fn settle(&mut self) -> Result<(), StoreError> {
        let Some(at) = self.passed_at.take() else {
            return Ok(());
        };
        self.thinning.keep(at);
        let passed = core::mem::take(&mut self.passed);
        let written = self.put(at, &passed);
        self.passed = passed;
        written
    }

    /// Writes the value `bytes` at `at`, behind the gap the track is in.
    fn put(&mut self, at: Tick, bytes: &[u8]) -> Result<(), StoreError> {
        if let Some(start) = self.gap_start() {
            // a held value's gap ends with the next write by itself
            if !self.holds
                && let Some(gap) = TickSpan::new(start, at)
            {
                self.writer.gap_over(gap)?;
            }
            self.lost = false;
        }
        self.known = self.known.max(Some(at));
        match self.writer.push(at, at, 0, bytes) {
            // a late value whose place a gap took meanwhile, or one larger than a track takes
            Err(StoreError::Refused(Refused::BadItem { .. })) => Ok(()),
            written => written,
        }
    }

    /// The feeder `by` writes from now on, its first value at `at`.
    fn taken_over(&mut self, by: FeederId, every: Millis<u32>, at: Tick) -> Result<(), StoreError> {
        let first = self.by.replace(by).is_none();
        if first {
            return Ok(());
        }
        let silence = self.known.map_or(0, |known| at.0.saturating_sub(known.0));
        if silence > SILENCE_MAX.get().max(nanos(every).get().saturating_mul(2)) {
            self.lose(None)?;
        }
        self.thinning.taken_over(every);
        Ok(())
    }
}
