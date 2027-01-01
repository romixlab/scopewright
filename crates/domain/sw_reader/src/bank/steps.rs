//! What the wires of a bank's signals are from when on, and from where that is not known.

use super::{Bank, PLANES, chunk_level, damaged, push_words, runs};
use crate::TrackReader;
use crate::source::TrackItems;
use core::ops::Range;
use eventfull_store::{BankChunk, BankWriter, OpenBank, StoreError};
use std::collections::BTreeMap;
use sw_capture::{Tick, Ticks};
use ww_si::units::Item;
use ww_si::{Count, Index};
use ww_tape::levels::{GapCause, Planes, Strength, StretchBuf};

/// From a time on one signal of a bank is at this level, or is not known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalStep {
    /// The time, of the session.
    pub at: Tick,
    /// The signal's number in the bank.
    pub signal: Index<Item, u32>,
    width: u32,
    /// The words of the level's planes one after the other; `None` where the signal is not known from here on.
    words: Option<Vec<u64>>,
}

impl SignalStep {
    /// The level's planes; `None` where the signal is not known from here on.
    pub fn level(&self) -> Option<Planes<'_>> {
        let words = self.words.as_deref()?;
        let size = words.len() / PLANES;
        let plane = |plane: usize| words.get(plane * size..(plane + 1) * size);
        let used = |at: usize| plane(at).filter(|plane| plane.iter().any(|word| *word != 0));
        let strength = match (used(2), used(3)) {
            (None, None) => None,
            _ => Some(Strength { weak: plane(2)?, special: plane(3)? }),
        };
        Some(Planes { value: plane(0)?, other: used(1), strength })
    }

    /// The level of each wire, the lowest first; `None` for one that is not known or neither 0 nor 1. A weak level counts as
    /// the level it is.
    pub fn wires(&self) -> Vec<Option<bool>> {
        let words = self.words.as_deref().unwrap_or_default();
        let size = words.len() / PLANES;
        let bit = |plane: usize, wire: u32| {
            let at = usize::try_from(wire / u64::BITS).ok().map(|at| plane * size + at);
            let word = at.and_then(|at| words.get(at)).copied().unwrap_or(0);
            word >> (wire % u64::BITS) & 1 == 1
        };
        // plane 1 is set for Z, X, U, W and "don't care", plane 0 is the value of the others
        (0..self.width).map(|wire| (!words.is_empty() && !bit(1, wire)).then(|| bit(0, wire))).collect()
    }
}

/// A step on the bank's own clock: when, of which signal, and the words of its planes.
type Step = (i64, u32, Option<Vec<u64>>);

impl Bank<'_> {
    /// The number of each signal, with the words of a plane of it.
    fn sizes(&self) -> impl Iterator<Item = (u32, usize)> + '_ {
        (0_u32..).zip(self.bank.shape().signals().iter().map(|signal| signal.width.words()))
    }

    /// Every step of part `part`, in order of time, then of the signals: a chunk, or behind the last one the open changes.
    /// `None` past those.
    fn steps(&self, part: usize) -> Result<Option<Vec<Step>>, StoreError> {
        let chunks = self.bank.chunks();
        let mut steps = match chunks.get(part) {
            Some(head) => {
                let chunk = self.chunk(part)?;
                self.chunk_steps(&chunk, head.first_tick)?
            }
            None if part > chunks.len() => return Ok(None),
            None => self.bank.open().map(|open| self.open_steps(open)).unwrap_or_default(),
        };
        // what a rule let go of, or what was not recorded, before the next part
        let end = chunks.get(part).map(|chunk| chunk.latest_end);
        let next = chunks.get(part + 1).map(|chunk| chunk.first_tick).or_else(|| self.bank.open().map(OpenBank::start));
        if let (Some(end), Some(next)) = (end, next)
            && next > end
        {
            steps.extend(self.sizes().map(|(signal, _)| (end, signal, None)));
        }
        // stable: the steps of a signal at one tick stay in their order
        steps.sort_by_key(|(at, signal, _)| (*at, *signal));
        Ok(Some(steps))
    }

    fn chunk_steps(&self, chunk: &BankChunk, start: i64) -> Result<Vec<Step>, StoreError> {
        let (mut steps, mut read) = (Vec::new(), StretchBuf::default());
        for (signal, size) in self.sizes() {
            let mut words = Vec::new();
            let is_known = chunk_level(chunk, (signal, size), start, &mut words)?;
            steps.push((start, signal, is_known.then_some(words)));
            for stretch in chunk.stretches(signal) {
                if stretch.is_gap() {
                    steps.push((stretch.first, signal, None));
                    continue;
                }
                chunk.changes(stretch, &mut read).map_err(damaged)?;
                steps.extend(changes((read.ticks(), read.levels()), (signal, size)));
            }
        }
        Ok(steps)
    }

    fn open_steps(&self, open: &OpenBank) -> Vec<Step> {
        let mut steps = Vec::new();
        for (signal, size) in self.sizes() {
            steps.push((open.start(), signal, open.level(signal).map(|level| words_of(level, size))));
            for run in runs(open, signal) {
                steps.extend(changes((run.ticks(), run.levels()), (signal, size)));
                steps.extend(run.gap().map(|(from, _)| (from, signal, None)));
            }
        }
        // what no writer vouched for yet is not told
        steps.retain(|(at, ..)| *at < open.known_to());
        steps
    }
}

/// The words of the planes of `level`, `size` of each.
fn words_of(level: Planes<'_>, size: usize) -> Vec<u64> {
    let mut words = Vec::with_capacity(size * PLANES);
    push_words(&mut words, level, size);
    words
}

/// The changes at `ticks` to `levels` of `signal`, `size` words a plane.
fn changes<'a>((ticks, levels): (&'a [i64], Planes<'a>), (signal, size): (u32, usize)) -> impl Iterator<Item = Step> + 'a {
    ticks
        .iter()
        .enumerate()
        .map_while(move |(i, tick)| Some((*tick, signal, Some(words_of(levels.part(i, 1, size)?, size)))))
}

impl TrackReader<'_> {
    /// Every step of part `part` of a bank of digital signals, in order of time. The parts follow each other in time, from
    /// 0 on, and each begins with what every signal is then, so a step can say what held already. `None` past the last
    /// part, and for any other track. A part is held whole: it is as much as one chunk of the store.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the part.
    pub fn signal_steps(&self, part: Count<Item, u32>) -> Result<Option<Vec<SignalStep>>, StoreError> {
        let Some(TrackItems::Bank(bank)) = &self.track.main else {
            return Ok(None);
        };
        let width = |signal| bank.bank.shape().signal(signal).map_or(0, |signal| u32::from(signal.width.get()));
        let step = |(at, signal, words): Step| SignalStep {
            at: self.session(at),
            signal: Index::new(signal),
            width: width(signal),
            words,
        };
        Ok(bank
            .steps(usize::try_from(part.get()).unwrap_or(usize::MAX))?
            .map(|steps| steps.into_iter().map(step).collect()))
    }

    /// The part of a bank to read first for what its signals are at `at` ([Self::signal_steps]).
    pub fn signal_part(&self, at: Tick) -> Count<Item, u32> {
        let Some(TrackItems::Bank(bank)) = &self.track.main else {
            return Count::new(0);
        };
        let (at, chunks) = (self.own(at), bank.bank.chunks());
        let is_open = bank.bank.open().is_some_and(|open| open.start() <= at);
        let begun = chunks.partition_point(|chunk| chunk.first_tick <= at);
        let part = if is_open { chunks.len() } else { begun.saturating_sub(1) };
        Count::new(u32::try_from(part).unwrap_or(u32::MAX))
    }

    /// From when on a bank of digital signals is known; `None` for any other track, and for a bank of which nothing is.
    pub fn signals_from(&self) -> Option<Tick> {
        let Some(TrackItems::Bank(bank)) = &self.track.main else {
            return None;
        };
        let first = bank.bank.chunks().first().map(|chunk| chunk.first_tick);
        first.or_else(|| bank.bank.open().map(OpenBank::start)).map(|at| self.session(at))
    }

    /// The time up to which a bank of digital signals is known, no step at it or after it; `None` for any other track, and
    /// for a bank of which nothing is.
    pub fn signals_known_to(&self) -> Option<Tick> {
        let Some(TrackItems::Bank(bank)) = &self.track.main else {
            return None;
        };
        bank.known_to().map(|at| self.session(at))
    }

    /// Writes what the signals of a bank are in `range` into `bank`, a bank of the same signals whose clock is `shift` ticks
    /// behind the session's. It begins with what each signal is at the start, or where `bank` is known to already, and
    /// leaves a signal unknown where it is not known here. `false` once `goes_on` said so; nothing for another track.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read this bank or write the other.
    pub fn copy_signals(
        &self,
        bank: &mut BankWriter,
        range: &Range<Tick>,
        (shift, goes_on): (Ticks, &dyn Fn() -> bool),
    ) -> Result<bool, StoreError> {
        let Some(known_to) = self.signals_known_to() else { return Ok(true) };
        let start = unwritten(bank, range.start, shift);
        let end = range.end.min(known_to);
        if start >= end {
            return Ok(true);
        }
        let mut copy = SignalsCopy { bank, shift, start, held: BTreeMap::new() };
        copy.bank.restart(copy.there(start), GapCause::NOT_RECORDED)?;
        let mut part = self.signal_part(start);
        while let Some(steps) = self.signal_steps(part)? {
            if !goes_on() {
                return Ok(false);
            }
            if copy.take_until(steps, end)? {
                break;
            }
            part = Count::new(part.get().saturating_add(1));
        }
        copy.give_held()?;
        copy.bank.advance(copy.there(end))?;
        Ok(true)
    }
}

/// From where a copy that is to begin at `start` goes on in `bank`, whose clock is `shift` ticks behind: where `bank` is known
/// to already, if that is later.
fn unwritten(bank: &BankWriter, start: Tick, shift: Ticks) -> Tick {
    let is_begun = bank.known_to() > Tick(0) || bank.open_changes() > 0;
    let written = Tick(bank.known_to().0.saturating_sub(shift.0));
    if is_begun { start.max(written) } else { start }
}

/// A copy of signals into another bank.
struct SignalsCopy<'b> {
    bank: &'b mut BankWriter,
    /// From the session's clock to that of the bank.
    shift: Ticks,
    /// Where the copy begins.
    start: Tick,
    /// What each signal is at the start, until it is written.
    held: BTreeMap<u32, SignalStep>,
}

impl SignalsCopy<'_> {
    /// `at` on the clock of the bank.
    fn there(&self, at: Tick) -> Tick {
        Tick(at.0.saturating_add(self.shift.0))
    }

    /// Takes those of `steps` before `end`; true where that was the last of them.
    fn take_until(&mut self, steps: Vec<SignalStep>, end: Tick) -> Result<bool, StoreError> {
        let is_last = steps.last().is_some_and(|last| last.at >= end);
        for step in steps.into_iter().take_while(|step| step.at < end) {
            self.take(step)?;
        }
        Ok(is_last)
    }

    /// Takes `step`: up to the start it is what its signal is there.
    fn take(&mut self, step: SignalStep) -> Result<(), StoreError> {
        if step.at <= self.start {
            self.held.insert(step.signal.get(), step);
            return Ok(());
        }
        self.give_held()?;
        let at = self.there(step.at);
        put(self.bank, &SignalStep { at, ..step })
    }

    /// Writes what each signal is at the start, once.
    fn give_held(&mut self) -> Result<(), StoreError> {
        let at = self.there(self.start);
        for held in core::mem::take(&mut self.held).into_values() {
            put(self.bank, &SignalStep { at, ..held })?;
        }
        Ok(())
    }
}

/// Writes `step`, on the clock of `bank`: every step before its time is in.
fn put(bank: &mut BankWriter, step: &SignalStep) -> Result<(), StoreError> {
    bank.advance(step.at)?;
    match step.level() {
        Some(level) => bank.push(step.signal.get(), &[step.at.0], level).map(|_| ()),
        None => bank.gap(step.signal.get(), step.at, GapCause::NOT_RECORDED),
    }
}
