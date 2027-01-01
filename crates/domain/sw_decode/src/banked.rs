//! The levels of a bank of digital signals: each signal has its own changes, at their own times.
//!
//! The channels of a bank are the wires of its signals, counted through: with signals of 1, 8 and 1 wires, channel 1 is wire 0
//! of the second signal and channel 9 the third signal. A level that is neither 0 nor 1, such as X or Z, is not known to a
//! decoder; a weak 0 or 1 counts as 0 or 1. The changes of one tick are one change: a decoder reads no order within a tick.

use crate::levels::{LevelReads, LevelsError, State};
use eventfull_signal::{Repeats, SignalRead, Step, Wire, joined, pick};
use eventfull_signal_store::{BankSignals, OpenError, RunSignals};
use std::sync::Arc;
use sw_capture::eventfull_store::{Store, StoreError};
use sw_capture::{RunId, Tick, TickSpan, Ticks, TrackId};
use sw_lines::Levels;
use ww_si::units::Item;
use ww_si::{Count, Index};
use ww_tape::bank::LevelsDefOwned;

/// The ticks a bank tells of, on the clock of its run.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Extent {
    first: i64,
    /// The first tick not known yet.
    end: i64,
}

impl Extent {
    /// How many there are.
    pub(crate) fn len(self) -> Count<Item, u64> {
        self.before(self.end)
    }

    /// How many lie before `to`.
    fn before(self, to: i64) -> Count<Item, u64> {
        let to = to.min(self.end);
        Count::new(u64::try_from(to.saturating_sub(self.first)).unwrap_or(0))
    }
}

/// The ticks the bank `track` of `run` tells of now.
pub(crate) fn ticks_held(store: &Store, (run, track): (RunId, TrackId)) -> Result<Extent, StoreError> {
    let bank = store.read_run(run)?.bank(track)?;
    let end = bank.known_to();
    let open = bank.open().map(|open| open.start());
    let first = bank.chunks().first().map(|chunk| chunk.first_tick).or(open);
    Ok(Extent { first: first.unwrap_or(end), end })
}

/// The channels of a bank in use, joined into one signal.
pub(crate) struct Banked {
    signal: Arc<dyn SignalRead>,
    /// From the clock of the run to the session's.
    shift: Ticks,
    /// The first tick at which every channel is known.
    begin: Option<Tick>,
    extent: Extent,
    /// How much earlier than its tick a change may have been, where the signals were sampled.
    early: Option<u64>,
}

impl Banked {
    /// The `channels` of the bank `track`, defined by `levels`, as run `run` of `store` holds them now. Without a channel it is
    /// the first signal, which tells how far the bank is known.
    pub(crate) fn open(
        store: &Store,
        (run, track): (RunId, TrackId),
        (levels, channels): (&LevelsDefOwned, &[usize]),
        shift: Ticks,
    ) -> Result<Self, LevelsError> {
        let bank = RunSignals::open(store, run)?.bank(store, track)?;
        let signal = joined(&parts_of(&bank, levels, channels)?)?;
        Ok(Self {
            begin: begin_of(&*signal)?,
            signal,
            shift,
            extent: ticks_held(store, (run, track))?,
            early: Some(levels.early).filter(|early| *early > 0),
        })
    }

    /// The time of `tick` on the session's clock.
    const fn time(&self, tick: i64) -> i64 {
        tick.saturating_add(self.shift.0)
    }

    /// The ticks of the run from the time `from` up to `to`; `None` when there are none.
    fn ticks(&self, (from, to): (i64, i64)) -> Option<TickSpan> {
        let tick = |time: i64| Tick(time.saturating_sub(self.shift.0));
        TickSpan::new(tick(from), tick(to)).filter(|_| from < to)
    }
}

/// Where a channel of a bank is.
struct Place {
    signal: u32,
    wire: Index<Wire, u32>,
}

/// The signal and the wire that are `channel` of the bank `levels`.
fn place_of(levels: &LevelsDefOwned, channel: usize) -> Result<Place, OpenError> {
    let mut wire = u32::try_from(channel).unwrap_or(u32::MAX);
    let mut signals = 0_u32;
    for signal in &levels.signals {
        if wire < signal.width.0 {
            return Ok(Place { signal: signals, wire: Index::new(wire) });
        }
        wire -= signal.width.0;
        signals = signals.saturating_add(1);
    }
    Err(OpenError::NoSignal { signal: signals })
}

/// The wires that are `channels` of `bank`, in their order.
fn parts_of(bank: &BankSignals, levels: &LevelsDefOwned, channels: &[usize]) -> Result<Vec<Arc<dyn SignalRead>>, LevelsError> {
    let channels: &[usize] = if channels.is_empty() { &[0] } else { channels };
    let places = channels.iter().map(|channel| place_of(levels, *channel)).collect::<Result<Vec<_>, _>>()?;
    let mut parts = Vec::new();
    // wires of one signal in a row are read once
    for places in places.chunk_by(|one, other| one.signal == other.signal) {
        let Some(first) = places.first() else { continue };
        let signal: Arc<dyn SignalRead> = Arc::new(bank.signal(Index::new(first.signal))?);
        let wires: Vec<_> = places.iter().map(|place| place.wire).collect();
        parts.push(pick(signal, &wires)?);
    }
    Ok(parts)
}

/// The first tick at which all of `signal` is known; `None` while it is not.
fn begin_of(signal: &dyn SignalRead) -> Result<Option<Tick>, LevelsError> {
    let all = TickSpan::new(Tick(i64::MIN), Tick(i64::MAX)).expect("the longest span has a length");
    let mut steps = signal.changes(all, Repeats::Last)?;
    loop {
        return Ok(match steps.next()? {
            Step::Start { level: None, .. } => continue,
            Step::Start { at, level: Some(_) } => Some(at),
            Step::Gap { span, then: Some(_), .. } => Some(span.end()),
            _ => None,
        });
    }
}

/// Puts `state` behind `states`, in place of one for the same time.
fn put(states: &mut Vec<State>, state: State) {
    match states.last_mut() {
        Some(last) if last.0 == state.0 => *last = state,
        _ => states.push(state),
    }
}

/// The levels in the first word of the planes `value` and `other`: a decoder has at most 64 lines.
fn known(value: Option<&u64>, other: Option<&u64>) -> Levels {
    Levels::new(value.copied().unwrap_or(0), other.copied().unwrap_or(0))
}

/// `levels` as a decoder reads them.
fn read(levels: eventfull_signal::Levels<'_>) -> Levels {
    known(levels.value.first(), levels.other.and_then(<[u64]>::first))
}

impl LevelReads for Banked {
    fn begin(&self) -> Option<i64> {
        self.begin.map(|begin| self.time(begin.0))
    }

    fn end(&self) -> i64 {
        self.time(self.signal.known_to().0)
    }

    fn sampled(&self) -> Option<u64> {
        self.early
    }

    fn reach(&self, from: i64, samples: Count<Item, u64>) -> Result<i64, LevelsError> {
        let Some(span) = self.ticks((from, self.end())) else {
            return Ok(i64::MAX);
        };
        let after = |tick: i64| self.time(tick).max(from.saturating_add(1));
        let mut left = usize::try_from(samples.get()).unwrap_or(usize::MAX);
        let mut steps = self.signal.changes(span, Repeats::Last)?;
        loop {
            match steps.next()? {
                Step::Start { .. } => {}
                Step::Changes(changes) => match changes.ticks.get(left) {
                    Some(tick) => return Ok(after(*tick)),
                    None => left = left.saturating_sub(changes.ticks.len()),
                },
                // a gap is passed at once, however long
                Step::Gap { span, .. } if left == 0 => return Ok(after(span.start().0)),
                Step::Gap { .. } => left -= 1,
                Step::Held(_) | Step::End(_) => return Ok(i64::MAX),
            }
        }
    }

    fn states(&mut self, span: (i64, i64), states: &mut Vec<State>) -> Result<(), LevelsError> {
        let Some(ticks) = self.ticks(span) else { return Ok(()) };
        let mut steps = self.signal.changes(ticks, Repeats::Last)?;
        loop {
            match steps.next()? {
                Step::Start { at, level } => put(states, (self.time(at.0), level.map(read))),
                Step::Changes(changes) => {
                    for (nth, (tick, value)) in changes.ticks.iter().zip(changes.value).enumerate() {
                        let other = changes.other.and_then(|other| other.get(nth));
                        put(states, (self.time(*tick), Some(known(Some(value), other))));
                    }
                }
                Step::Gap { span, then, .. } => {
                    put(states, (self.time(span.start().0), None));
                    if let Some(level) = then {
                        put(states, (self.time(span.end().0), Some(read(level))));
                    }
                }
                Step::Held(to) | Step::End(to) => {
                    if self.time(to.0) < span.1 {
                        put(states, (self.time(to.0), None));
                    }
                    return Ok(());
                }
            }
        }
    }

    fn held(&self, to: i64) -> (Count<Item, u64>, Count<Item, u64>) {
        (self.extent.before(to.saturating_sub(self.shift.0)), self.extent.len())
    }
}
