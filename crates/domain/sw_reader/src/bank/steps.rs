//! What the wires of a bank's signals are from when on, and from where that is not known.

use super::{Bank, PLANES, chunk_level, damaged, runs};
use crate::source::TrackItems;
use crate::TrackReader;
use eventfull_store::{BankChunk, OpenBank, StoreError};
use sw_capture::Tick;
use ww_si::units::Item;
use ww_si::{Count, Index};
use ww_tape::levels::{Planes, StretchBuf};

/// From a time on the wires of one signal of a bank are at these levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalStep {
    /// The time, of the session.
    pub at: Tick,
    /// The signal's number in the bank.
    pub signal: Index<Item, u32>,
    /// The level of each wire, the lowest first; `None` for one that is not known or neither 0 nor 1.
    pub wires: Vec<Option<bool>>,
}

/// A step on the bank's own clock.
type Step = (i64, u32, Vec<Option<bool>>);

/// The `width` wires of the level whose planes are `planes`; a weak level counts as the level it is.
fn wires_of(planes: [Option<&[u64]>; PLANES], width: u32) -> Vec<Option<bool>> {
    let bit = |plane: usize, wire: u32| {
        let words = planes.get(plane).copied().flatten().unwrap_or_default();
        let word = usize::try_from(wire / u64::BITS).ok().and_then(|at| words.get(at)).copied().unwrap_or(0);
        word >> (wire % u64::BITS) & 1 == 1
    };
    // plane 1 is set for Z, X, U, W and "don't care", plane 0 is the value of the others
    (0..width).map(|wire| (!bit(1, wire)).then(|| bit(0, wire))).collect()
}

fn lost(width: u32) -> Vec<Option<bool>> {
    vec![None; usize::try_from(width).unwrap_or(0)]
}

impl Bank<'_> {
    /// The width of each signal in wires, by its number.
    fn widths(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        (0_u32..).zip(self.bank.shape().signals().iter().map(|signal| u32::from(signal.width.get())))
    }

    /// Every step of part `part`, in order of time, then of the signals: a chunk, or behind the last one the open changes.
    /// `None` past those.
    fn steps(&self, part: usize) -> Result<Option<Vec<Step>>, StoreError> {
        let chunks = self.bank.chunks();
        let mut steps = match chunks.get(part) {
            Some(head) => self.chunk_steps(&self.chunk(part)?, head.first_tick)?,
            None if part > chunks.len() => return Ok(None),
            None => self.bank.open().map(|open| self.open_steps(open)).unwrap_or_default(),
        };
        // what a rule let go of, or what was not recorded, before the next part
        let end = chunks.get(part).map(|chunk| chunk.latest_end);
        let next = chunks.get(part + 1).map(|chunk| chunk.first_tick).or_else(|| self.bank.open().map(OpenBank::start));
        if let (Some(end), Some(next)) = (end, next)
            && next > end
        {
            steps.extend(self.widths().map(|(signal, width)| (end, signal, lost(width))));
        }
        // stable: the steps of a signal at one tick stay in their order
        steps.sort_by_key(|(at, signal, _)| (*at, *signal));
        Ok(Some(steps))
    }

    fn chunk_steps(&self, chunk: &BankChunk, start: i64) -> Result<Vec<Step>, StoreError> {
        let (mut steps, mut read, mut words) = (Vec::new(), StretchBuf::default(), Vec::new());
        for (signal, width) in self.widths() {
            words.clear();
            let size = self.width(signal);
            let is_known = chunk_level(chunk, (signal, size), start, &mut words)?;
            let plane = |plane: usize| words.get(plane * size..(plane + 1) * size);
            let held = is_known.then(|| wires_of(core::array::from_fn(plane), width));
            steps.push((start, signal, held.unwrap_or_else(|| lost(width))));
            for stretch in chunk.stretches(signal) {
                if stretch.is_gap() {
                    steps.push((stretch.first, signal, lost(width)));
                    continue;
                }
                chunk.changes(stretch, &mut read).map_err(damaged)?;
                steps.extend(changes((read.ticks(), read.levels()), (signal, width, size)));
            }
        }
        Ok(steps)
    }

    fn open_steps(&self, open: &OpenBank) -> Vec<Step> {
        let mut steps = Vec::new();
        for (signal, width) in self.widths() {
            let held = open.level(signal).map(|level| wires_of(level.by_number(), width));
            steps.push((open.start(), signal, held.unwrap_or_else(|| lost(width))));
            for run in runs(open, signal) {
                steps.extend(changes((run.ticks(), run.levels()), (signal, width, self.width(signal))));
                steps.extend(run.gap().map(|(from, _)| (from, signal, lost(width))));
            }
        }
        // what no writer vouched for yet is not told
        steps.retain(|(at, ..)| *at < open.known_to());
        steps
    }
}

/// The changes at `ticks` to `levels` of `signal`, `width` wires in `size` words a plane.
fn changes<'a>((ticks, levels): (&'a [i64], Planes<'a>), (signal, width, size): (u32, u32, usize)) -> impl Iterator<Item = Step> + 'a {
    ticks.iter().enumerate().map_while(move |(i, tick)| Some((*tick, signal, wires_of(levels.part(i, 1, size)?.by_number(), width))))
}

impl TrackReader<'_> {
    /// Every step of part `part` of a bank of digital signals, in order of time. The parts follow each other in time, from
    /// 0 on, and each begins with what every signal is then, so a step can say what held already. `None` past the last
    /// part, and for any other track. A part is held whole: it is as much as one chunk of the store.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the part.
    pub fn signal_steps(&self, part: Count<Item, usize>) -> Result<Option<Vec<SignalStep>>, StoreError> {
        let Some(TrackItems::Bank(bank)) = &self.track.main else { return Ok(None) };
        let step = |(at, signal, wires)| SignalStep { at: self.session(at), signal: Index::new(signal), wires };
        Ok(bank.steps(part.get())?.map(|steps| steps.into_iter().map(step).collect()))
    }

    /// The part of a bank to read first for what its signals are at `at` ([Self::signal_steps]).
    pub fn signal_part(&self, at: Tick) -> Count<Item, usize> {
        let Some(TrackItems::Bank(bank)) = &self.track.main else { return Count::new(0) };
        let (at, chunks) = (self.own(at), bank.bank.chunks());
        let is_open = bank.bank.open().is_some_and(|open| open.start() <= at);
        let begun = chunks.partition_point(|chunk| chunk.first_tick <= at);
        Count::new(if is_open { chunks.len() } else { begun.saturating_sub(1) })
    }

    /// The time up to which a bank of digital signals is known, no step at it or after it; `None` for any other track, and
    /// for a bank of which nothing is.
    pub fn signals_known_to(&self) -> Option<Tick> {
        let Some(TrackItems::Bank(bank)) = &self.track.main else { return None };
        bank.known_to().map(|at| self.session(at))
    }
}
