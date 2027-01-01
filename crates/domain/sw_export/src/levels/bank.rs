//! The levels of a bank of signals, a line of the export for each wire.

use super::{Change, Changes};
use crate::lane::bank::{Shown, reader, shown, source};
use crate::{OpenError, lane};
use eventfull_export_host::api::Level;
use eventfull_store::{Store, StoreError};
use eventfull_time::{Tick, TickSpan, Ticks};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use sw_capture::{Captures, TrackId};
use sw_reader::{SignalStep, TrackSource, signal_path};
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::bank::{LevelsDefOwned, SignalNameOwned};
use ww_tape::{TrackDefOwned, TrackKindOwned};

/// The name of every wire of `bank`, those of one signal after each other, the lowest first: `top.clk`, `top.bus[3]`.
pub(super) fn wires(bank: &LevelsDefOwned) -> impl Iterator<Item = String> + '_ {
    let mut names: HashMap<u32, &SignalNameOwned> = HashMap::new();
    for name in bank.names.iter().filter(|name| !name.name.is_empty()) {
        // a signal seen at many places of a design goes by the first
        names.entry(name.signal.0).or_insert(name);
    }
    (0_u32..).zip(&bank.signals).flat_map(move |(number, signal)| {
        let path = names.get(&number).map_or_else(|| format!("channel {number}"), |name| signal_path(bank, name));
        let is_bus = signal.width.0 > 1;
        (0..signal.width.0).map(move |wire| if is_bus { format!("{path}[{wire}]") } else { path.clone() })
    })
}

/// The signals of a bank; `None` for any other track.
pub(super) fn signals_of(def: &TrackDefOwned) -> Option<&LevelsDefOwned> {
    match &def.kind {
        TrackKindOwned::Levels(bank) => Some(bank),
        _ => None,
    }
}

/// Where the wires of a run's signals go.
struct Places {
    /// The place among the lines of the lane of each wire; `None` for a wire the lane's newest run does not have.
    lines: Vec<Option<usize>>,
    /// Where in [Self::lines] the wires of each signal begin.
    starts: Vec<usize>,
}

impl Places {
    /// The places of the wires of `bank` among `lines`, by their names.
    fn of(bank: &LevelsDefOwned, lines: &HashMap<String, usize>) -> Self {
        let starts = bank.signals.iter().scan(0_usize, |before, signal| {
            let start = *before;
            *before = start.saturating_add(usize::try_from(signal.width.0).unwrap_or(usize::MAX));
            Some(start)
        });
        Self {
            lines: wires(bank).map(|wire| lines.get(&wire).copied()).collect(),
            starts: starts.collect(),
        }
    }

    /// Each line `step` tells the level of.
    fn of_step<'a>(&'a self, step: &'a SignalStep) -> impl Iterator<Item = (usize, Level)> + 'a {
        let start = usize::try_from(step.signal.get()).ok().and_then(|signal| self.starts.get(signal));
        let lines = start.and_then(|start| self.lines.get(*start..)).unwrap_or_default();
        lines.iter().zip(step.wires()).filter_map(|(line, wire)| Some(((*line)?, level(wire))))
    }
}

fn level(wire: Option<bool>) -> Level {
    match wire {
        Some(true) => Level::High,
        Some(false) => Level::Low,
        None => Level::NotRecorded,
    }
}

/// The stretch being read.
struct Reading {
    source: TrackSource,
    places: Places,
    part: Count<Item, u32>,
    /// What every line is at the start of the stretch, until it is given.
    held: Option<Vec<Level>>,
}

/// The levels of a bank over a span, read in pieces.
pub(super) struct BankLevels {
    store: Arc<Store>,
    track: TrackId,
    /// From the bank's clock to the session's.
    shift: Ticks,
    /// The number of the bank's first line among those of the export.
    first: usize,
    /// The place of each line of the bank by its name.
    lines: HashMap<String, usize>,
    /// The level of every line of the bank where nothing is recorded.
    unrecorded: Vec<Level>,
    /// The stretches not read to their end.
    shown: VecDeque<Shown>,
    reading: Option<Reading>,
    /// Read and not given yet.
    ready: VecDeque<Change>,
}

impl BankLevels {
    /// The levels of the bank `track`, as its newest run defines it in `bank`, over `span` of session time. Its first line
    /// has the number `first`.
    pub(super) fn open(
        captures: &Captures,
        (track, bank): (TrackId, &LevelsDefOwned),
        (first, span): (usize, TickSpan),
    ) -> Result<Self, OpenError> {
        let timeline = captures.store().timeline().map_err(OpenError::Store)?;
        let lane = timeline.track(track).map_err(OpenError::Store)?;
        let shift = lane.clock.and_then(|clock| captures.placement().shift(clock)).unwrap_or(Ticks(0));
        let own = lane::moved(span, Ticks(shift.0.saturating_neg()));
        let mut lines = HashMap::new();
        let mut unrecorded = Vec::new();
        for (place, wire) in wires(bank).enumerate() {
            // two signals of one name: the lines after the first are not recorded, as no name tells them apart
            lines.entry(wire).or_insert(place);
            unrecorded.push(Level::NotRecorded);
        }
        Ok(Self {
            store: Arc::clone(captures.store()),
            track,
            shift,
            first,
            lines,
            unrecorded,
            shown: shown(&lane, own),
            reading: None,
            ready: VecDeque::new(),
        })
    }

    /// Begins with the first stretch of `shown`; `None` where its run has no such bank.
    fn begin(&self, (run, span): Shown) -> Result<Option<Reading>, StoreError> {
        let source = source(&self.store, run)?;
        let described = self.store.described(run)?;
        let Some(bank) = described.track_by_id(self.track).and_then(signals_of) else {
            return Ok(None);
        };
        let Some(part) = reader(&source, self.track)?.map(|reader| reader.signal_part(span.start())) else {
            return Ok(None);
        };
        let held = Some(self.unrecorded.clone());
        Ok(Some(Reading { places: Places::of(bank, &self.lines), source, part, held }))
    }

    /// Reads the next part of the first stretch into `ready`.
    fn read(&mut self, (run, span): Shown) -> Result<(), StoreError> {
        let Some(mut reading) = self.reading.take().map_or_else(|| self.begin((run, span)), |reading| Ok(Some(reading)))? else {
            self.shown.pop_front();
            return Ok(());
        };
        let bank = reader(&reading.source, self.track)?;
        let known_to = bank.as_ref().and_then(|bank| bank.signals_known_to()).unwrap_or(span.start());
        let end = known_to.min(span.end());
        let steps = bank.map(|bank| bank.signal_steps(reading.part)).transpose()?.flatten();
        let is_over = steps.as_ref().is_none_or(|steps| steps.last().is_some_and(|last| last.at >= end));
        for step in steps.unwrap_or_default().iter().take_while(|step| step.at < end) {
            self.take(&mut reading, step, span.start());
        }
        reading.part = Count::new(reading.part.get().saturating_add(1));
        if !is_over {
            self.reading = Some(reading);
            return Ok(());
        }
        self.give_held(&mut reading, span.start());
        self.shown.pop_front();
        // the next stretch says what every line is from where it begins
        if self.shown.front().is_none_or(|(_, next)| next.start() > end) {
            let lost: Vec<_> = self.unrecorded.iter().copied().enumerate().map(|of| self.change(end, of)).collect();
            self.ready.extend(lost);
        }
        Ok(())
    }

    /// Takes `step`: what is before `start` or at it is what the lines are there.
    fn take(&mut self, reading: &mut Reading, step: &SignalStep, start: Tick) {
        if step.at > start {
            self.give_held(reading, start);
            let changes = reading.places.of_step(step).map(|of| self.change(step.at, of));
            let changes: Vec<Change> = changes.collect();
            self.ready.extend(changes);
        } else if let Some(held) = &mut reading.held {
            for (line, level) in reading.places.of_step(step) {
                if let Some(held) = held.get_mut(line) {
                    *held = level;
                }
            }
        }
    }

    /// Gives what every line is at `start`, once.
    fn give_held(&mut self, reading: &mut Reading, start: Tick) {
        let held: Vec<_> = reading.held.take().into_iter().flatten().enumerate().map(|of| self.change(start, of)).collect();
        self.ready.extend(held);
    }

    /// The change of `line` to `level` at `at` of the bank's clock.
    fn change(&self, at: Tick, (line, level): (usize, Level)) -> Change {
        Change {
            at: at.0.saturating_add(self.shift.0),
            signal: self.first + line,
            level,
        }
    }
}

impl Changes for BankLevels {
    fn next(&mut self) -> Result<Option<Change>, StoreError> {
        while self.ready.is_empty() {
            let Some(shown) = self.shown.front().copied() else {
                return Ok(None);
            };
            self.read(shown)?;
        }
        Ok(self.ready.pop_front())
    }
}
