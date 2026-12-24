//! How fast a decoder decodes (DEC-6): what it was fed over the last second, and how far it is behind its input.
//!
//! The counts are atomics the pass adds to; reading them takes no lock and never holds the decoder back. The time comes
//! from the session's clock, so a test may stand it still.

use crate::pass::DecodeError;
use core::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use sw_capture::eventfull_store::EventReads;
use sw_capture::{Captures, RunId, TrackId};
use sw_link::WorkOwned;
use ww_si::units::Byte;
use ww_si::{Count, Nanos, Permille};

/// The time one slot counts.
const SLOT: Nanos<i64> = Nanos::new(100_000_000);
/// The slots a rate is read over: one second.
const WINDOW: i64 = 10;
/// The slots kept: those of the window, the one being filled, and one to spare for a reader that comes late.
const SLOTS: usize = 12;
/// How long one batch may take while the rate before it is still told; past it the decoder stands still.
const BATCH_TIME_MAX: Nanos<i64> = Nanos::new(5_000_000_000);
/// Most items one read of the input adds up; past it, the newest ones stand for the rest.
const ARRIVED_MAX: u64 = 20_000;
/// No time yet.
const NEVER: i64 = i64::MIN;

/// Gives the session time now.
type Now = Arc<dyn Fn() -> Nanos<i64> + Send + Sync>;

/// What was done in one tenth of a second.
#[derive(Default)]
struct Slot {
    /// Which tenth since the session's zero, plus one; 0 for a slot never used.
    number: AtomicU64,
    /// Bytes decoded.
    bytes: AtomicU64,
    /// Nanoseconds in the decoder itself.
    inside: AtomicU64,
    /// Nanoseconds of the whole decoding, reads and writes with it.
    whole: AtomicU64,
}

/// What a decoder did lately. One pass at a time adds to it; anyone may read.
pub struct Counts {
    now: Now,
    slots: [Slot; SLOTS],
    /// The start of the last item decoded.
    decoded_to: AtomicI64,
    /// When the batch under way began.
    since: AtomicI64,
    /// When the last batch ended.
    ended: AtomicI64,
}

impl fmt::Debug for Counts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Counts").field("decoded_to", &self.decoded_to).finish_non_exhaustive()
    }
}

/// What came in at the inputs of a decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Arrived {
    /// The bytes of the last second.
    pub bytes: Count<Byte, u64>,
    /// The start of the first item, in session time.
    pub first: Option<Nanos<i64>>,
    /// The start of the newest item, in session time.
    pub newest: Option<Nanos<i64>>,
}

/// How fast a decoder decodes. Bytes are those of the items as the recording stores them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate {
    /// The bytes decoded in the last second.
    pub decoded: Count<Byte, u64>,
    /// The bytes that arrived in the last second.
    pub arrived: Count<Byte, u64>,
    /// How much later than the last item decoded the newest one is.
    pub behind: Nanos<u64>,
    /// The share of the decoding time spent in the decoder itself.
    pub in_decoder: Permille<u16>,
}

/// The tenth of a second that holds the session time `at`.
const fn slot_of(at: i64) -> i64 {
    at.div_euclid(SLOT.get())
}

/// How [Slot::number] says the tenth `slot`.
fn number(slot: i64) -> u64 {
    u64::try_from(slot.saturating_add(1)).unwrap_or(0)
}

/// The part of `amount` done by `at`, when all of it was done evenly over `from..=to`.
fn part_by(at: i64, (from, to): (i64, i64), amount: u64) -> u64 {
    // first: work that took no time is not done yet at its own start
    if at <= from {
        return 0;
    }
    if at >= to {
        return amount;
    }
    let whole = i128::from(to) - i128::from(from);
    let done = i128::from(at) - i128::from(from);
    let part = (i128::from(amount) * done).checked_div(whole).unwrap_or(0);
    u64::try_from(part).unwrap_or(amount)
}

/// The nanoseconds from `from` to `to`; 0 when it is not later.
fn between(from: i64, to: i64) -> u64 {
    u64::try_from(to.saturating_sub(from)).unwrap_or(0)
}

impl Counts {
    /// Counts of nothing yet, with the session time `now` gives.
    pub fn new(now: Now) -> Self {
        Self {
            now,
            slots: core::array::from_fn(|_| Slot::default()),
            decoded_to: AtomicI64::new(NEVER),
            since: AtomicI64::new(NEVER),
            ended: AtomicI64::new(NEVER),
        }
    }

    fn time(&self) -> i64 {
        (self.now)().get()
    }

    /// Starts over for another run: nothing of it is decoded yet.
    pub(crate) fn begin(&self) {
        self.decoded_to.store(NEVER, Ordering::Relaxed);
    }

    /// Notes that a batch is being read. What it holds is told to the [Batch] once it is known.
    pub(crate) fn batch(self: &Arc<Self>) -> Batch {
        let from = self.time();
        self.since.store(from, Ordering::Relaxed);
        Batch { counts: Arc::clone(self), from, has_items: false }
    }

    /// Adds `amount`, done evenly over `span`, to what `of` names in each slot of it.
    fn spread(&self, span: (i64, i64), amount: u64, of: fn(&Slot) -> &AtomicU64) {
        let (from, to) = span;
        let last = slot_of(to);
        // what is older than the window is not read any more
        let first = slot_of(from).clamp(last.saturating_sub(WINDOW), last);
        let mut done = part_by(first.saturating_mul(SLOT.get()), span, amount);
        for slot in first..=last {
            let by = if slot == last {
                amount
            } else {
                part_by(slot.saturating_add(1).saturating_mul(SLOT.get()), span, amount)
            };
            if let Some(kept) = self.slot(slot) {
                of(kept).fetch_add(by.saturating_sub(done), Ordering::Relaxed);
            }
            done = by;
        }
    }

    /// The place of the tenth `slot`, emptied when it held an older one.
    fn slot(&self, slot: i64) -> Option<&Slot> {
        let place = self.place(slot)?;
        let number = number(slot);
        if place.number.load(Ordering::Relaxed) != number {
            // a reader leaves out a slot without a number
            place.number.store(0, Ordering::Release);
            for count in [&place.bytes, &place.inside, &place.whole] {
                count.store(0, Ordering::Relaxed);
            }
            place.number.store(number, Ordering::Release);
        }
        Some(place)
    }

    fn place(&self, slot: i64) -> Option<&Slot> {
        let at = slot.rem_euclid(i64::try_from(SLOTS).ok()?);
        self.slots.get(usize::try_from(at).ok()?)
    }

    /// The sums of bytes, of the time in the decoder and of the whole time over the last full second.
    fn sums(&self) -> (u64, u64, u64) {
        let now = self.time();
        let since = self.since.load(Ordering::Relaxed);
        let ended = self.ended.load(Ordering::Relaxed);
        // what a batch under way did is not known before its end: the second before it stands until then
        let waits = since != NEVER && ended != NEVER && now.saturating_sub(since) < BATCH_TIME_MAX.get();
        let end = slot_of(if waits { ended } else { now });
        let mut sums = (0_u64, 0_u64, 0_u64);
        for slot in end.saturating_sub(WINDOW)..end {
            let Some(place) = self.place(slot).filter(|place| place.number.load(Ordering::Acquire) == number(slot)) else {
                continue;
            };
            sums.0 = sums.0.saturating_add(place.bytes.load(Ordering::Relaxed));
            sums.1 = sums.1.saturating_add(place.inside.load(Ordering::Relaxed));
            sums.2 = sums.2.saturating_add(place.whole.load(Ordering::Relaxed));
        }
        sums
    }

    /// The rate over the last second, against what `arrived`.
    pub fn rate(&self, arrived: &Arrived) -> Rate {
        let (bytes, inside, whole) = self.sums();
        let share = u128::from(inside).saturating_mul(1_000).checked_div(u128::from(whole)).unwrap_or(0);
        let decoded_to = Some(self.decoded_to.load(Ordering::Relaxed)).filter(|at| *at != NEVER);
        // with nothing decoded yet it is behind by all there is
        let from = decoded_to.or(arrived.first.map(Nanos::get));
        let behind = from.zip(arrived.newest).map_or(0, |(from, newest)| between(from, newest.get()));
        Rate {
            decoded: Count::new(bytes),
            arrived: arrived.bytes,
            behind: Nanos::new(behind),
            in_decoder: Permille::new(u16::try_from(share.min(1_000)).unwrap_or(1_000)),
        }
    }
}

/// A batch under way; its whole time is counted when this drops.
pub(crate) struct Batch {
    counts: Arc<Counts>,
    from: i64,
    has_items: bool,
}

/// What of a batch the counts need.
pub(crate) struct Fed {
    bytes: u64,
    /// The start of its last item.
    to: Option<i64>,
    /// When the decoder got it.
    at: i64,
}

impl Batch {
    /// Notes that the decoder gets `work` now.
    pub(crate) fn feeds(&mut self, work: &[WorkOwned]) -> Fed {
        self.has_items = true;
        let items = work.iter().filter_map(|work| match work {
            WorkOwned::Item { start, item, .. } => Some((start.get(), item.len())),
            _ => None,
        });
        let (mut bytes, mut to) = (0_u64, None);
        for (start, len) in items {
            bytes = bytes.saturating_add(u64::try_from(len).unwrap_or(u64::MAX));
            to = to.max(Some(start));
        }
        Fed { bytes, to, at: self.counts.time() }
    }

    /// Notes that the decoder is done with what it was `fed`.
    pub(crate) fn decoded(&self, fed: &Fed) {
        let span = (fed.at, self.counts.time().max(fed.at));
        self.counts.spread(span, fed.bytes, |slot| &slot.bytes);
        if let Some(to) = fed.to {
            self.counts.decoded_to.fetch_max(to, Ordering::Relaxed);
        }
    }
}

/// Runs `decode`, a call of the decoder itself, and counts its time in `batch`.
pub(crate) fn inside<T>(batch: Option<&Batch>, decode: impl FnOnce() -> T) -> T {
    let Some(Batch { counts, .. }) = batch else { return decode() };
    let from = counts.time();
    let made = decode();
    let to = counts.time().max(from);
    counts.spread((from, to), between(from, to), |slot| &slot.inside);
    made
}

impl Drop for Batch {
    fn drop(&mut self) {
        let to = self.counts.time().max(self.from);
        // a look that found nothing is no decoding
        if self.has_items {
            self.counts.spread((self.from, to), between(self.from, to), |slot| &slot.whole);
        }
        self.counts.ended.store(to, Ordering::Relaxed);
        self.counts.since.store(NEVER, Ordering::Relaxed);
    }
}

/// What arrived on `tracks` of `run` in the second before the session time `now`; no bytes for a run that closed.
///
/// # Errors
///
/// [DecodeError] when the store does not read.
pub fn arrived(captures: &Captures, (run, tracks): (RunId, &[TrackId]), now: Nanos<i64>) -> Result<Arrived, DecodeError> {
    let shift = captures.place_of(run)?.ok_or(DecodeError::Unplaced)?.shift.0;
    let since = now.get().saturating_sub(SLOT.get().saturating_mul(WINDOW)).saturating_sub(shift);
    let store = captures.store();
    let Some(live) = store.snapshot()?.runs.remove(&run) else {
        return closed(captures, (run, tracks), shift);
    };
    let mut arrived = Arrived::default();
    for track in tracks.iter().filter_map(|track| live.tracks.get(track)) {
        let reads = track.reads(store.cache().clone())?;
        arrived.reach(&reads, shift);
        arrived.bytes = arrived.bytes.saturating_add(bytes_since(&reads, since)?);
    }
    Ok(arrived)
}

/// Where the items on `tracks` of `run` start, a run that closed: nothing arrives there.
fn closed(captures: &Captures, (run, tracks): (RunId, &[TrackId]), shift: i64) -> Result<Arrived, DecodeError> {
    let held = captures.store().read_run(run)?;
    let mut arrived = Arrived::default();
    for track in tracks {
        arrived.reach(&held.chain_of(*track).event_reads(*track)?, shift);
    }
    Ok(arrived)
}

impl Arrived {
    /// Takes in where the items of `reads` start.
    fn reach(&mut self, reads: &EventReads<'_>, shift: i64) {
        let Some((first, newest)) = reads.extent() else { return };
        let (first, newest) = (Nanos::new(first.saturating_add(shift)), Nanos::new(newest.saturating_add(shift)));
        self.first = Some(self.first.map_or(first, |known| known.min(first)));
        self.newest = Some(self.newest.map_or(newest, |known| known.max(newest)));
    }
}

/// The bytes of the items of `reads` from the tick `since` on.
fn bytes_since(reads: &EventReads<'_>, since: i64) -> Result<Count<Byte, u64>, DecodeError> {
    let end = reads.end_ordinal();
    let from = reads.lower_bound(since)?.min(end);
    let read_from = from.max(end.saturating_sub(ARRIVED_MAX));
    let mut held: Count<Byte, u64> = Count::new(0);
    for item in reads.iter_items(read_from..end) {
        held = held.saturating_add(Count::new(u64::try_from(item?.payload.len()).unwrap_or(u64::MAX)));
    }
    let (all, read) = (u128::from(end - from), u128::from(end - read_from));
    let scaled = u128::from(held.get()).saturating_mul(all).checked_div(read).unwrap_or(0);
    Ok(Count::new(u64::try_from(scaled).unwrap_or(u64::MAX)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;

    const MILLI: i64 = 1_000_000;

    /// Counts on a clock that stands where the test puts it.
    fn counts() -> (Arc<Counts>, Arc<AtomicI64>) {
        let clock = Arc::new(AtomicI64::new(0));
        let read = Arc::clone(&clock);
        (Arc::new(Counts::new(Arc::new(move || Nanos::new(read.load(Ordering::Relaxed))))), clock)
    }

    /// An item of `len` bytes that starts at `start`.
    fn item(start: i64, len: usize) -> WorkOwned {
        WorkOwned::Item {
            port: 0,
            start: Nanos::new(start),
            end: Nanos::new(start),
            item: MaxLen::new(vec![0; len]).expect("a short item"),
        }
    }

    /// Decodes one item of `len` bytes that starts at `start`: 1 ms to read, `takes` in the decoder, 1 ms to write.
    fn decode((counts, clock): (&Arc<Counts>, &AtomicI64), (start, len): (i64, usize), takes: i64) {
        let mut batch = counts.batch();
        clock.fetch_add(MILLI, Ordering::Relaxed);
        let fed = batch.feeds(&[item(start, len)]);
        inside(Some(&batch), || clock.fetch_add(takes, Ordering::Relaxed));
        batch.decoded(&fed);
        clock.fetch_add(MILLI, Ordering::Relaxed);
    }

    #[test]
    fn the_rate_is_of_the_last_second_alone() {
        let (counts, clock) = counts();
        for at in 0..30 {
            clock.store(at * 100 * MILLI, Ordering::Relaxed);
            let len = if at < 15 { 9_000 } else { 100 };
            decode((&counts, &clock), (at * 100 * MILLI, len), 0);
        }
        clock.store(3_000 * MILLI, Ordering::Relaxed);
        let rate = counts.rate(&Arrived::default());
        assert_eq!(rate.decoded.get(), 1_000, "ten items of 100 bytes");
        clock.store(9_000 * MILLI, Ordering::Relaxed);
        assert_eq!(counts.rate(&Arrived::default()).decoded.get(), 0, "it stands still since");
    }

    #[test]
    fn a_batch_that_takes_no_time_counts_also_where_a_tenth_begins() {
        for at in [0, 300 * MILLI, 350 * MILLI] {
            let (counts, clock) = counts();
            clock.store(at, Ordering::Relaxed);
            let mut batch = counts.batch();
            let fed = batch.feeds(&[item(at, 7)]);
            batch.decoded(&fed);
            drop(batch);
            clock.store(at + 100 * MILLI, Ordering::Relaxed);
            assert_eq!(counts.rate(&Arrived::default()).decoded.get(), 7, "decoded at {at} ns");
        }
    }

    #[test]
    fn the_share_of_the_decoder_leaves_out_reads_and_writes() {
        let (counts, clock) = counts();
        decode((&counts, &clock), (0, 10), 8 * MILLI);
        clock.store(500 * MILLI, Ordering::Relaxed);
        assert_eq!(counts.rate(&Arrived::default()).in_decoder.get(), 800, "8 ms of 10 ms");
    }

    #[test]
    fn a_long_batch_counts_over_the_time_it_took() {
        let (counts, clock) = counts();
        // 4 s for 4,000 bytes: 1,000 bytes/s, though they all end at once
        decode((&counts, &clock), (0, 4_000), 3_998 * MILLI);
        clock.store(4_000 * MILLI, Ordering::Relaxed);
        let decoded = counts.rate(&Arrived::default()).decoded.get();
        assert!((990..=1_010).contains(&decoded), "{decoded} bytes in the last second");
    }

    #[test]
    fn a_batch_under_way_does_not_look_like_a_stop() {
        let (counts, clock) = counts();
        for at in 0..20 {
            clock.store(at * 100 * MILLI, Ordering::Relaxed);
            decode((&counts, &clock), (0, 100), 0);
        }
        clock.store(2_000 * MILLI, Ordering::Relaxed);
        let batch = counts.batch();
        clock.store(3_500 * MILLI, Ordering::Relaxed);
        assert!(counts.rate(&Arrived::default()).decoded.get() > 0, "the second before the batch stands");
        clock.store(9_000 * MILLI, Ordering::Relaxed);
        assert_eq!(counts.rate(&Arrived::default()).decoded.get(), 0, "it hangs in that batch");
        drop(batch);
    }

    #[test]
    fn it_is_behind_by_what_it_has_not_decoded() {
        let (counts, clock) = counts();
        let arrived = Arrived {
            bytes: Count::new(100_000),
            first: Some(Nanos::new(1_000)),
            newest: Some(Nanos::new(13_000)),
        };
        assert_eq!(counts.rate(&arrived).behind.get(), 12_000, "nothing is decoded: all of it");
        decode((&counts, &clock), (4_000, 1), 0);
        let rate = counts.rate(&arrived);
        assert_eq!((rate.behind.get(), rate.arrived.get()), (9_000, 100_000));
        decode((&counts, &clock), (13_000, 1), 0);
        assert_eq!(counts.rate(&arrived).behind.get(), 0, "all is decoded");
        counts.begin();
        assert_eq!(counts.rate(&arrived).behind.get(), 12_000, "another pass starts over");
    }
}
