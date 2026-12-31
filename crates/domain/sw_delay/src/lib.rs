//! How far the drawn data of each source is behind, and where that time goes (REC-26): from the device to the PC, from
//! there to the store, and from there to the first frame that drew it.
//!
//! The one that writes a track has its [Meter]. It gives a [Sample] of the newest item of a batch, at most one each
//! 20 ms, so an item costs nothing of its own and nothing is logged. Whoever draws the store says once a frame
//! what it drew ([Delays::drawn]). A [Reader] tells the [Delay] over the last 10 s.
//!
//! Every time is given by the caller, as a tick of the session's clock: nothing here reads a clock.

use eventfull_core::TrackId;
use eventfull_time::{Tick, TickSpan, Ticks};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use ww_si::{Count, Nanos, units};

/// The time a [Delay] is told over: long enough to see that it grows, short enough to tell how it is now.
const WINDOW: Ticks = Ticks(10_000_000_000);

/// The least time between two samples of one source: about one a frame.
const SAMPLE_EVERY: Ticks = Ticks(20_000_000);

/// Most samples kept of one source: those of [WINDOW], and some more.
const SAMPLES_MAX: Count<units::Sample, u16> = Count::new(512);

/// The parts of the window compared to tell whether the delay grows.
const SLICES: usize = 5;

/// The least samples of a part of the window: fewer say more of one frame than of the delay.
const SLICE_SAMPLES_MIN: Count<units::Sample, u8> = Count::new(4);

/// The least the delay grows from the first part of the window to the last to be told: less is the unrest of frames.
const GROWTH_MIN: Ticks = Ticks(20_000_000);

/// How long after a frame that did not show a sample another view may still be the first to show it. Later, the person
/// went back to it, and the time until then is no delay.
const OTHER_VIEW_MAX: Ticks = Ticks(100_000_000);

/// What the name of a delay's own track ends with after that of its source: words no property of a device and no register is
/// called.
const TRACK_SUFFIX: &str = " (how far behind)";

/// The name of the track that records the delay of the source `name`.
#[must_use]
pub fn track_name(name: &str) -> String {
    format!("{name}{TRACK_SUFFIX}")
}

/// Whether `name` is that of a delay's own track, which has no delay itself.
#[must_use]
pub fn is_track(name: &str) -> bool {
    name.ends_with(TRACK_SUFFIX)
}

/// `mutex` locked: the crate's one way to take a lock.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the samples were held poisoned them")
}

/// When the device took an item, on the session's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    /// The device's time, mapped.
    pub at: Tick,
    /// How far the map may be off.
    pub error: Ticks,
}

/// The times of one item: the newest of a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    /// When the device took it; `None` where the device gives no time, or its clock was not read yet.
    pub taken: Option<Taken>,
    /// When it came to the PC.
    pub arrived: Tick,
    /// When the store had it.
    pub stored: Tick,
    /// Where it stands on the timeline.
    pub at: Tick,
}

/// A frame that drew a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// Before it read the store.
    pub begun: Tick,
    /// Once it had drawn.
    pub done: Tick,
    /// The time it showed.
    pub span: TickSpan,
}

/// The middle and the 95 % of a time over the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spread {
    /// Half of the samples took no longer.
    pub median: Nanos<i64>,
    /// 95 % of the samples took no longer.
    pub most: Nanos<i64>,
}

/// How far a source is behind, over the last 10 s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delay {
    /// The parts that are known, together: from the device's time where [Self::to_pc] is known, else from the arrival, up
    /// to the frame where [Self::to_frame] is known, else to the store.
    pub behind: Spread,
    /// From the device to the PC; `None` where the device gives no time or its clock is not read yet.
    pub to_pc: Option<Spread>,
    /// How far [Self::to_pc] may be off, as the device's clock is mapped.
    pub error: Option<Nanos<i64>>,
    /// From the arrival to the store.
    pub to_store: Spread,
    /// From the store to the first frame that drew it; `None` while nothing draws it.
    pub to_frame: Option<Spread>,
    /// It grows steadily: the PC does not keep up.
    pub grows: bool,
}

/// A [Sample] and the frame that drew it.
#[derive(Debug, Clone, Copy)]
struct Seen {
    sample: Sample,
    drawn: Option<Tick>,
    /// When a frame first left it out: it showed another time.
    left_out: Option<Tick>,
}

impl Seen {
    fn of(sample: Sample) -> Self {
        Self { sample, drawn: None, left_out: None }
    }

    /// Takes a `frame` that shows its track or not.
    fn take(&mut self, frame: Frame, shows: bool) {
        if self.drawn.is_some() || self.sample.stored > frame.begun {
            return;
        }
        if shows && frame.span.contains(self.sample.at) {
            let other_view = |since: Tick| between(since, frame.done) <= OTHER_VIEW_MAX;
            if self.left_out.is_none_or(other_view) {
                self.drawn = Some(frame.done);
            }
        } else {
            self.left_out.get_or_insert(frame.done);
        }
    }

    /// The parts `ends` asks for, together; `None` where one of them is not known.
    fn total(&self, ends: Ends) -> Option<Ticks> {
        let from = if ends.device { self.sample.taken?.at } else { self.sample.arrived };
        Some(between(from, self.end(ends)?))
    }

    /// When the parts `ends` asks for were over.
    fn end(&self, ends: Ends) -> Option<Tick> {
        if ends.frame { self.drawn } else { Some(self.sample.stored) }
    }
}

/// Which of the outer parts of a delay are known.
#[derive(Debug, Clone, Copy)]
struct Ends {
    device: bool,
    frame: bool,
}

impl Ends {
    /// Those of `seen`, oldest first: the device's time as the newest sample has it, a frame where any was drawn.
    fn of<'a>(seen: impl DoubleEndedIterator<Item = &'a Seen> + Clone) -> Self {
        Self {
            device: seen.clone().next_back().is_some_and(|newest| newest.sample.taken.is_some()),
            frame: seen.clone().any(|seen| seen.drawn.is_some()),
        }
    }
}

/// A source whose delay is measured.
#[derive(Debug)]
struct Metered {
    role: String,
    name: String,
    track: TrackId,
    /// Oldest first, at most [SAMPLES_MAX].
    seen: Mutex<VecDeque<Seen>>,
    /// Its writer is gone.
    is_over: AtomicBool,
}

/// Measures the delay of one source: held by what writes its track, and over once it is dropped.
#[derive(Debug)]
pub struct Meter {
    metered: Arc<Metered>,
    /// When the last sample came.
    last: Option<Tick>,
}

impl Meter {
    /// Whether an item that came at `arrived` is far enough from the last sample to be one.
    #[must_use]
    pub fn is_due(&self, arrived: Tick) -> bool {
        self.last.is_none_or(|last| between(last, arrived) >= SAMPLE_EVERY)
    }

    /// Takes `sample`; the oldest go past the window.
    pub fn take(&mut self, sample: Sample) {
        self.last = Some(sample.arrived);
        let mut seen = locked(&self.metered.seen);
        while seen.len() >= usize::from(SAMPLES_MAX.get())
            || seen.front().is_some_and(|old| between(old.sample.arrived, sample.arrived) > WINDOW)
        {
            seen.pop_front();
        }
        seen.push_back(Seen::of(sample));
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.metered.is_over.store(true, Ordering::Release);
    }
}

/// Reads the delay a [Meter] measures.
#[derive(Debug, Clone)]
pub struct Reader(Arc<Metered>);

impl Reader {
    /// The role of the source's device.
    #[must_use]
    pub fn role(&self) -> &str {
        &self.0.role
    }

    /// The name of the source on its device.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// Whether nothing writes the source any more.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.0.is_over.load(Ordering::Acquire)
    }

    /// The delay over the last 10 s before `now`; `None` while nothing came in it.
    #[must_use]
    pub fn delay(&self, now: Tick) -> Option<Delay> {
        let seen = locked(&self.0.seen);
        let recent = seen.iter().filter(|seen| between(seen.sample.arrived, now) <= WINDOW);
        let ends = Ends::of(recent.clone());
        let taken = recent.clone().filter_map(|seen| Some(between(seen.sample.taken?.at, seen.sample.arrived)));
        let error = recent.clone().filter_map(|seen| seen.sample.taken).map(|taken| taken.error).max();
        let drawn = recent.clone().filter_map(|seen| Some(between(seen.sample.stored, seen.drawn?)));
        let totals: Vec<Ticks> = recent.clone().filter_map(|seen| seen.total(ends)).collect();
        let first = recent.clone().next().map_or(now, |seen| seen.sample.arrived);
        Some(Delay {
            behind: spread(totals.iter().copied())?,
            to_pc: spread(taken).filter(|_| ends.device),
            error: error.filter(|_| ends.device).map(|error| Nanos::new(error.0)),
            to_store: spread(recent.map(|seen| between(seen.sample.arrived, seen.sample.stored)))?,
            to_frame: spread(drawn),
            grows: between(first, now).0 >= WINDOW.0 / 2 && grows(&totals),
        })
    }

    /// The middle delay, as [Delay::behind] counts it, of the samples whose last known part ended after `after` and up to
    /// `now`; `None` without any.
    #[must_use]
    pub fn since(&self, after: Tick, now: Tick) -> Option<Nanos<i64>> {
        let seen = locked(&self.0.seen);
        let ends = Ends::of(seen.iter());
        let is_new = |seen: &&Seen| seen.end(ends).is_some_and(|end| end > after && end <= now);
        spread(seen.iter().filter(is_new).filter_map(|seen| seen.total(ends))).map(|spread| spread.median)
    }
}

/// The delays of the sources a store is written from. A clone is the same.
#[derive(Debug, Clone, Default)]
pub struct Delays(Arc<Mutex<Vec<Reader>>>);

impl Delays {
    /// Measures the delay of the source `name` of `role`, written on `track`, until the meter is dropped.
    #[must_use]
    pub fn meter(&self, role: &str, name: &str, track: TrackId) -> Meter {
        let metered = Arc::new(Metered {
            role: role.to_owned(),
            name: name.to_owned(),
            track,
            seen: Mutex::default(),
            is_over: AtomicBool::new(false),
        });
        let mut readers = locked(&self.0);
        // the sources written now bound them
        readers.retain(|reader| !reader.is_over());
        readers.push(Reader(metered.clone()));
        Meter { metered, last: None }
    }

    /// The sources written now, in the order they began.
    #[must_use]
    pub fn readers(&self) -> Vec<Reader> {
        locked(&self.0).iter().filter(|reader| !reader.is_over()).cloned().collect()
    }

    /// The store was drawn in `frame`, which had a lane for each track `shows` picks. To be called once a frame.
    pub fn drawn(&self, frame: Frame, shows: impl Fn(TrackId) -> bool) {
        for Reader(metered) in self.readers() {
            let shows = shows(metered.track);
            // the newest wait for a frame, those before the last drawn one do not
            for seen in locked(&metered.seen).iter_mut().rev() {
                if seen.drawn.is_some() {
                    break;
                }
                seen.take(frame, shows);
            }
        }
    }
}

/// The time from `from` to `to`; none where the clocks have `to` before it, within the error of their map.
fn between(from: Tick, to: Tick) -> Ticks {
    Ticks(to.0.saturating_sub(from.0).max(0))
}

/// The middle and the 95 % of `times`; `None` without any.
fn spread(times: impl Iterator<Item = Ticks>) -> Option<Spread> {
    let mut sorted: Vec<Ticks> = times.collect();
    sorted.sort_unstable();
    let most = (sorted.len() * 95).div_ceil(100).checked_sub(1)?;
    Some(Spread {
        median: Nanos::new(middle(&sorted)?.0),
        most: Nanos::new(sorted.get(most)?.0),
    })
}

/// The middle one of `sorted`, the lower of two.
fn middle(sorted: &[Ticks]) -> Option<Ticks> {
    sorted.get(sorted.len().checked_sub(1)? / 2).copied()
}

/// Whether `delays`, oldest first, grow from each part of the window to the next.
fn grows(delays: &[Ticks]) -> bool {
    if delays.len() < SLICES * usize::from(SLICE_SAMPLES_MIN.get()) {
        return false;
    }
    let slices = delays.chunks(delays.len().div_ceil(SLICES)).filter_map(|slice| {
        let mut sorted = slice.to_vec();
        sorted.sort_unstable();
        middle(&sorted)
    });
    let middles: Vec<Ticks> = slices.collect();
    let (Some(first), Some(last)) = (middles.first(), middles.last()) else {
        return false;
    };
    middles.is_sorted_by(|one, next| one < next) && last.0.saturating_sub(first.0) >= GROWTH_MIN.0
}

#[cfg(test)]
mod tests;
