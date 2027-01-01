//! The takes of one signal as one signal: captures of the same wires lie after each other on a lane, each a run of its own.
//! What lies between two of them was not recorded, and a take begins with its levels, by no change.

use core::cmp::Ordering;
use core::ops::Range;
use eventfull_signal::{
    At, ColumnsBuf, Fact, FactBuf, Facts, GapCause, LevelsBuf, ReadError, Repeats, SignalCursor, SignalInfo, SignalRead, Step,
    Steps, columns_by_changes, known_part,
};
use std::sync::Arc;
use sw_capture::{Tick, TickSpan};

/// A take, over the ticks from its first known one up to where it ends or the next one begins.
struct Take {
    signal: Arc<dyn SignalRead>,
    span: TickSpan,
}

/// The takes of a signal, in order of time, at least one.
struct InTurn {
    info: SignalInfo,
    takes: Vec<Take>,
    known_to: Tick,
    is_ended: bool,
}

/// The `takes` of a signal, all of one clock, as one signal. Where two overlap the later one is read from its start on.
///
/// `None` where nothing is known of any. A take of another clock or of other wires than the last one is left out.
///
/// # Errors
///
/// [ReadError] when the start of a take does not read.
pub(crate) fn in_turn(takes: &[Arc<dyn SignalRead>]) -> Result<Option<Arc<dyn SignalRead>>, ReadError> {
    let mut known = Vec::new();
    for signal in takes {
        if let Some(span) = known_over(&**signal)? {
            known.push(Take { signal: Arc::clone(signal), span });
        }
    }
    known.sort_by_key(|take| take.span.start());
    let Some(last) = known.last() else { return Ok(None) };
    let of = *last.signal.info();
    let (known_to, is_ended) = (last.signal.known_to(), last.signal.is_ended());
    known.retain(|take| (take.signal.info().width, take.signal.info().clock) == (of.width, of.clock));
    let info = known.iter().map(|take| take.signal.info()).fold(of, |info, other| SignalInfo {
        alphabet: info.alphabet.max(other.alphabet),
        early: info.early.max(other.early),
        ..info
    });
    Ok(Some(Arc::new(InTurn { info, takes: apart(known), known_to, is_ended })))
}

/// From the first tick `signal` is known at up to the first it is not known at yet.
fn known_over(signal: &dyn SignalRead) -> Result<Option<TickSpan>, ReadError> {
    let first = match signal.value_at(Tick(i64::MIN), &mut LevelsBuf::default())? {
        At::Gap(before) => before.end(),
        At::Level { .. } => Tick(i64::MIN),
        At::NotYet | At::Ended => return Ok(None),
    };
    Ok(TickSpan::new(first, signal.known_to()).filter(|span| !span.is_instant()))
}

/// `takes`, in order of their start, each ended a tick before the next one begins: so the levels a take begins with are never
/// taken for a change of the one before.
fn apart(takes: Vec<Take>) -> Vec<Take> {
    let mut apart: Vec<Take> = Vec::with_capacity(takes.len());
    for take in takes {
        let end_max = Tick(take.span.start().0.saturating_sub(1));
        if let Some(before) = apart.last_mut()
            && before.span.end() > end_max
        {
            match TickSpan::new(before.span.start(), end_max).filter(|span| !span.is_instant()) {
                Some(span) => before.span = span,
                None => {
                    apart.pop();
                }
            }
        }
        apart.push(take);
    }
    apart
}

impl InTurn {
    /// The take that holds all ticks of `columns`, whose bounds are `bounds`: behind the last one nothing is known anyway.
    fn take_over(&self, [start, end]: [Tick; 2]) -> Option<&Take> {
        let at = self.takes.partition_point(|take| take.span.start() <= start).checked_sub(1)?;
        let is_last = at + 1 == self.takes.len();
        self.takes.get(at).filter(|take| is_last || end <= take.span.end())
    }

    /// The columns from `at` on that one take holds, with that take.
    fn stretch(&self, bounds: &[Tick], at: usize) -> Option<(&Take, Range<usize>)> {
        let start = *bounds.get(at)?;
        let take = self.take_over([start, *bounds.get(at + 1)?])?;
        let holds = |end: &Tick| self.take_over([start, *end]).is_some();
        let more = bounds.get(at + 1..)?.iter().take_while(|end| holds(end)).count();
        Some((take, at..at + more))
    }
}

impl SignalRead for InTurn {
    fn info(&self) -> &SignalInfo {
        &self.info
    }

    fn known_to(&self) -> Tick {
        self.known_to
    }

    fn is_ended(&self) -> bool {
        self.is_ended
    }

    fn changes(&self, range: TickSpan, repeats: Repeats) -> Result<Box<dyn SignalCursor + '_>, ReadError> {
        let facts = TakeFacts::new(&self.takes, known_part(self, range), repeats);
        Ok(Box::new(Steps::new(self, range, repeats, facts)))
    }

    /// Each take draws its own columns, by its summaries where it has some; only those at its edges are read by changes.
    fn columns(&self, bounds: &[Tick], out: &mut ColumnsBuf) -> Result<(), ReadError> {
        out.begin(&self.info);
        let mut part = ColumnsBuf::default();
        let mut at = 0;
        while at + 1 < bounds.len() {
            let of = match self.stretch(bounds, at) {
                Some((take, of)) => {
                    take.signal.columns(bounds.get(of.start..=of.end).unwrap_or_default(), &mut part)?;
                    of
                }
                None => {
                    columns_by_changes(self, bounds.get(at..=at + 1).unwrap_or_default(), &mut part)?;
                    at..at + 1
                }
            };
            for (i, column) in part.columns().iter().enumerate() {
                out.push(*column, part.first(i), part.last(i));
            }
            at = of.end;
        }
        Ok(())
    }
}

/// A stretch nothing is known of, whose end was not met yet.
#[derive(Clone, Copy)]
struct Hole {
    start: Tick,
    cause: GapCause,
}

/// What the takes tell over a range, one after the other.
struct TakeFacts<'a> {
    takes: &'a [Take],
    start: Tick,
    limit: Tick,
    repeats: Repeats,
    /// The take read, or read next.
    at: usize,
    cursor: Option<Box<dyn SignalCursor + 'a>>,
    hole: Option<Hole>,
    is_told: bool,
    is_done: bool,
}

/// What a step of a take came to.
enum Turn {
    Tell(Fact),
    /// Nothing to tell.
    On,
    /// The take is read.
    Over,
}

impl<'a> TakeFacts<'a> {
    /// The facts over `known`, the known part of a range; none where there is none.
    fn new(takes: &'a [Take], known: Option<TickSpan>, repeats: Repeats) -> Self {
        let (start, limit) = known.map_or((Tick(0), Tick(0)), |span| (span.start(), span.end()));
        // the take that ends right at the start tells the levels just before it
        let at = takes.partition_point(|take| take.span.end() < start);
        let begins = takes.get(at).map_or(Ordering::Greater, |take| take.span.start().cmp(&start));
        let cause = if at == 0 { GapCause::NotStarted } else { GapCause::NotRecorded };
        let hole = (begins == Ordering::Greater).then_some(Hole { start, cause });
        Self {
            takes,
            start,
            limit,
            repeats,
            at,
            cursor: None,
            hole,
            is_told: false,
            is_done: known.is_none(),
        }
    }

    /// Begins to read the next take; false where none is left in the range.
    fn enter(&mut self) -> Result<bool, ReadError> {
        let is_in = |take: &&Take| take.span.start() < self.limit || take.span.start() <= self.start;
        let Some(take) = self.takes.get(self.at).filter(is_in) else {
            return Ok(false);
        };
        let from = self.start.max(take.span.start());
        let to = self.limit.min(take.span.end()).max(from);
        let range = TickSpan::new(from, to).unwrap_or(TickSpan::instant(from));
        self.cursor = Some(take.signal.changes(range, self.repeats)?);
        Ok(true)
    }

    /// Takes one step of the take read.
    fn step(&mut self, into: &mut FactBuf) -> Result<Turn, ReadError> {
        let (Some(cursor), Some(take)) = (&mut self.cursor, self.takes.get(self.at)) else {
            return Ok(Turn::Over);
        };
        Ok(match cursor.next()? {
            Step::Start { level: None, .. } => Turn::On,
            Step::Start { level: Some(level), .. } => match self.hole.take() {
                Some(hole) => {
                    into.level.set(level);
                    Turn::Tell(gap(hole, take.span.start(), true))
                }
                None if self.is_told => Turn::On,
                None => {
                    into.level.set(level);
                    Turn::Tell(Fact::Before)
                }
            },
            Step::Changes(changes) => {
                into.changes.extend(changes);
                Turn::Tell(Fact::Changes)
            }
            Step::Gap { span, cause, then } => {
                let hole = self.hole.take().unwrap_or(Hole { start: span.start(), cause });
                if let Some(level) = then {
                    into.level.set(level);
                    Turn::Tell(gap(hole, span.end(), true))
                } else {
                    self.hole = Some(hole);
                    Turn::On
                }
            }
            Step::Held(_) | Step::End(_) => Turn::Over,
        })
    }

    /// Goes behind the take read: what follows it was not recorded.
    fn leave(&mut self) {
        self.cursor = None;
        let end = self.takes.get(self.at).map_or(self.limit, |take| take.span.end()).max(self.start);
        // a range of no tick is told of no gap, so its first fact is this one
        if self.hole.is_none() && (end < self.limit || !self.is_told) {
            self.hole = Some(Hole { start: end.min(self.limit), cause: GapCause::NotRecorded });
        }
        self.at += 1;
    }
}

/// The gap `hole` up to `end`, behind which the levels are known where it `is_stated`.
fn gap(hole: Hole, end: Tick, is_stated: bool) -> Fact {
    Fact::Gap {
        span: TickSpan::new(hole.start, end).unwrap_or(TickSpan::instant(hole.start)),
        cause: hole.cause,
        is_stated,
    }
}

impl Facts for TakeFacts<'_> {
    fn next(&mut self, into: &mut FactBuf) -> Result<Fact, ReadError> {
        while !self.is_done {
            if self.cursor.is_none() && !self.enter()? {
                self.is_done = true;
                return Ok(self.hole.take().map_or(Fact::Done, |hole| gap(hole, self.limit, false)));
            }
            match self.step(into)? {
                Turn::Tell(fact) => {
                    self.is_told = true;
                    return Ok(fact);
                }
                Turn::On => {}
                Turn::Over => self.leave(),
            }
        }
        Ok(Fact::Done)
    }
}

#[cfg(test)]
mod tests;
