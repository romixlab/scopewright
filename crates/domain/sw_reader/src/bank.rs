//! A bank of digital signals read as items: each change of a signal is one, in order of time, then of the signals.
//!
//! The level a signal is said to have where its bank begins is an item too, though the store counts it as no change: else the
//! first value of a signal would be missing. So is one said anew behind a stretch without data. A chunk that goes on from the
//! one before states the levels that hold on, and those are no items.
//!
//! Chunks follow each other in time and each counts its changes, so the place of an item is known from the chunks alone.
//! The changes of one chunk are put in order when one of them is asked for, and kept until another chunk is.

mod stated;
mod steps;
#[cfg(test)]
mod tests;
mod told;

pub use stated::is_stated;
pub use steps::SignalStep;
pub use told::signal_path;
pub(crate) use told::{FIELDS, Signals};

use crate::source::ItemIter;
use core::ops::Range;
use eventfull_core::TrackId;
use eventfull_store::{BankChunk, BankReader, BankRun, CodecError, EventItem, OpenBank, RunReader, StoreError};
use std::sync::{Arc, Mutex, PoisonError};
use ww_tape::levels::{LevelBuf, LevelsReadError, Planes, StretchBuf};

/// The planes of a level: value, other, weak and special.
pub(crate) const PLANES: usize = 4;
/// The bytes of the signal's number at the start of an item.
pub(crate) const SIGNAL_BYTES: usize = 4;

/// The changes of one bank.
pub(crate) struct Bank<'r> {
    run: &'r RunReader,
    bank: BankReader,
    /// The place of the first item of each chunk, then of the open changes, then behind them all.
    starts: Vec<u64>,
    /// How many levels each chunk, then the open changes, state at their start as items.
    stated: Vec<u64>,
    /// The changes no chunk has yet, up to where the writer said that every one is in.
    open: Arc<InOrder>,
    // a leaf lock: a chunk is put in order before it is taken
    kept: Mutex<Option<(usize, Arc<InOrder>)>>,
}

/// One change, or a level stated: when, of which signal, and where its words start.
struct Change {
    /// The level is that at the start of the bank or behind a stretch without data. The store gives it no number.
    is_stated: bool,
    tick: i64,
    signal: u32,
    at: usize,
}

/// Changes in order of time, then of the signals.
#[derive(Default)]
struct InOrder {
    changes: Vec<Change>,
    /// The four planes of each change one after the other.
    words: Vec<u64>,
}

impl InOrder {
    /// Takes the first `count` changes of `signal`, of `width` words a plane.
    fn take(&mut self, signal: u32, width: usize, (ticks, levels, count): (&[i64], Planes<'_>, usize)) {
        for (i, tick) in ticks.iter().take(count).enumerate() {
            let Some(level) = levels.part(i, 1, width) else { return };
            self.changes.push(Change { is_stated: false, tick: *tick, signal, at: self.words.len() });
            push_words(&mut self.words, level, width);
        }
    }

    fn sorted(mut self) -> Self {
        // the changes of a signal stand in their order already, those of one tick too; what is stated comes before them all
        self.changes.sort_by_key(|change| (change.tick, !change.is_stated, change.signal));
        self
    }

    /// The change at `place` as an item of ordinal `ordinal`; its words end where a signal of `width` words has them.
    fn item(&self, place: usize, ordinal: u64, width: impl Fn(u32) -> usize) -> Option<EventItem> {
        let change = self.changes.get(place)?;
        let words = self.words.get(change.at..)?.get(..width(change.signal) * PLANES)?;
        Some(EventItem {
            ordinal,
            start: change.tick,
            end: change.tick,
            flags: 0,
            payload: payload(change.signal, words),
            suspect: false,
        })
    }

    fn before(&self, tick: i64) -> usize {
        self.changes.partition_point(|change| change.tick < tick)
    }
}

/// Puts the four planes of `level` behind `words`, a plane that is not there as zeros.
fn push_words(words: &mut Vec<u64>, level: Planes<'_>, width: usize) {
    for plane in level.by_number() {
        let end = words.len() + width;
        words.extend(plane.unwrap_or_default().iter().take(width));
        words.resize(end, 0);
    }
}

/// The bytes of an item: the signal's number and the words of its planes, little-endian.
fn payload(signal: u32, words: &[u64]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(SIGNAL_BYTES + size_of_val(words));
    bytes.extend(signal.to_le_bytes());
    bytes.extend(words.iter().flat_map(|word| word.to_le_bytes()));
    bytes
}

fn damaged(error: LevelsReadError) -> StoreError {
    StoreError::Codec(CodecError::LevelsRead(error))
}

impl<'r> Bank<'r> {
    /// Bank `track` of `run` as it is held now.
    ///
    /// # Errors
    ///
    /// [StoreError] when it cannot be read.
    pub(crate) fn open(run: &'r RunReader, track: TrackId) -> Result<Self, StoreError> {
        let bank = run.bank(track)?;
        let open = bank.open().map(|open| open_changes(&bank, open)).unwrap_or_default();
        let open_stated = open.changes.iter().filter(|change| change.is_stated).count() as u64;
        let counts = bank.chunks().iter().map(|chunk| chunk.count);
        let counts = counts.chain([(open.changes.len() as u64).saturating_sub(open_stated)]);
        let in_chunks = (0..bank.chunks().len()).map(|unit| stated::count(run, &bank, unit).get());
        let stated: Vec<u64> = in_chunks.chain([open_stated]).collect();
        let mut starts = Vec::with_capacity(stated.len() + 1);
        let mut held = 0_u64;
        for (count, stated) in counts.zip(&stated) {
            starts.push(held);
            held = held.saturating_add(count).saturating_add(*stated);
        }
        starts.push(held);
        Ok(Self {
            run,
            bank,
            starts,
            stated,
            open: Arc::new(open),
            kept: Mutex::new(None),
        })
    }

    pub(crate) fn len(&self) -> u64 {
        self.starts.last().copied().unwrap_or(0)
    }

    /// The first tick not known yet; `None` while nothing is.
    pub(crate) fn known_to(&self) -> Option<i64> {
        Some(self.bank.known_to()).filter(|at| *at != i64::MIN)
    }

    /// The words of a plane of `signal`.
    fn width(&self, signal: u32) -> usize {
        self.bank.shape().signal(signal).map_or(0, |signal| signal.width.words())
    }

    /// The ordinal of the first change of unit `unit`: a chunk, or the open changes behind the last one.
    fn first_ordinal(&self, unit: usize) -> u64 {
        first_ordinal(&self.bank, unit)
    }

    fn unit(&self, unit: usize) -> Result<Arc<InOrder>, StoreError> {
        if unit >= self.bank.chunks().len() {
            return Ok(Arc::clone(&self.open));
        }
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((_, changes)) = kept.filter(|(at, _)| *at == unit) {
            return Ok(changes);
        }
        let chunk = self.chunk(unit)?;
        let changes = Arc::new(self.in_order(unit, &chunk)?);
        *self.kept.lock().unwrap_or_else(PoisonError::into_inner) = Some((unit, Arc::clone(&changes)));
        Ok(changes)
    }

    fn chunk(&self, unit: usize) -> Result<Arc<BankChunk>, StoreError> {
        let chunk = self.run.bank_chunk(&self.bank, unit)?;
        chunk.ok_or_else(|| damaged(LevelsReadError::NoStretch))
    }

    fn in_order(&self, unit: usize, chunk: &BankChunk) -> Result<InOrder, StoreError> {
        let (mut all, mut read) = (InOrder::default(), StretchBuf::default());
        if self.stated.get(unit).is_some_and(|stated| *stated > 0) {
            let start = self.bank.chunks().get(unit).map_or(0, |chunk| chunk.first_tick);
            stated::take(&mut all, self.bank.shape(), (start, chunk));
        }
        for (signal, of) in (0_u32..).zip(self.bank.shape().signals()) {
            for stretch in chunk.stretches(signal).iter().filter(|stretch| !stretch.is_gap()) {
                chunk.changes(stretch, &mut read).map_err(damaged)?;
                all.take(signal, of.width.words(), (read.ticks(), read.levels(), read.ticks().len()));
            }
        }
        Ok(all.sorted())
    }

    /// The unit that holds the item at `position`.
    fn unit_of(&self, position: u64) -> usize {
        self.starts.partition_point(|start| *start <= position).saturating_sub(1)
    }

    /// The position of the first change at `tick` or after it.
    pub(crate) fn lower_bound(&self, tick: i64) -> Result<u64, StoreError> {
        let unit = self.bank.chunks().partition_point(|chunk| chunk.latest_end <= tick);
        let start = self.starts.get(unit).copied().unwrap_or_else(|| self.len());
        if self.bank.chunks().get(unit).is_some_and(|chunk| tick <= chunk.first_tick) {
            return Ok(start);
        }
        Ok(start.saturating_add(self.unit(unit)?.before(tick) as u64))
    }

    /// The position of the item of that ordinal; `None` for one a rule let go of.
    pub(crate) fn position(&self, ordinal: u64) -> Result<Option<u64>, StoreError> {
        let units = 0..=self.bank.chunks().len();
        if let Some(name) = stated::Name::of(ordinal) {
            return self.position_stated(name);
        }
        let places = units.map(|unit| (self.first_ordinal(unit), self.first_change(unit), self.starts.get(unit + 1)));
        Ok(places
            .filter_map(|(first, from, to)| Some((first, from?, *to?)))
            .find_map(|(first, from, to)| ordinal.checked_sub(first).map(|nth| from.saturating_add(nth)).filter(|at| *at < to)))
    }

    /// The position of the first change of unit `unit`, behind what it states.
    fn first_change(&self, unit: usize) -> Option<u64> {
        Some(self.starts.get(unit)?.saturating_add(*self.stated.get(unit)?))
    }

    /// The position of the level stated that `name` names.
    fn position_stated(&self, name: stated::Name) -> Result<Option<u64>, StoreError> {
        let is_of = |unit: &usize| self.first_ordinal(*unit) == name.first && self.stated.get(*unit).is_some_and(|stated| *stated > 0);
        let Some(unit) = (0..self.stated.len()).find(is_of) else {
            return Ok(None);
        };
        let changes = self.unit(unit)?;
        let mut stated = changes.changes.iter().take_while(|change| change.is_stated);
        let nth = stated.position(|change| change.signal == name.signal);
        Ok(nth.zip(self.starts.get(unit)).map(|(nth, start)| start.saturating_add(nth as u64)))
    }

    pub(crate) fn start(&self, position: u64) -> Result<Option<i64>, StoreError> {
        Ok(self.get(position)?.map(|item| item.start))
    }

    /// The start of the last change at `tick` or before it.
    pub(crate) fn last_start(&self, tick: i64) -> Result<Option<i64>, StoreError> {
        let after = match tick.checked_add(1) {
            Some(after) => self.lower_bound(after)?,
            None => self.len(),
        };
        after.checked_sub(1).map_or(Ok(None), |last| self.start(last))
    }

    pub(crate) fn get(&self, position: u64) -> Result<Option<EventItem>, StoreError> {
        if position >= self.len() {
            return Ok(None);
        }
        let unit = self.unit_of(position);
        let changes = self.unit(unit)?;
        Ok(self.item(&changes, unit, position))
    }

    fn item(&self, changes: &InOrder, unit: usize, position: u64) -> Option<EventItem> {
        let nth = position.checked_sub(*self.starts.get(unit)?)?;
        let first = self.first_ordinal(unit);
        let place = usize::try_from(nth).ok()?;
        let ordinal = match nth.checked_sub(*self.stated.get(unit)?) {
            Some(nth) => first.saturating_add(nth),
            None => stated::Name { first, signal: changes.changes.get(place)?.signal }.ordinal(),
        };
        changes.item(place, ordinal, |signal| self.width(signal))
    }

    /// The changes at `positions`; it ends after an error.
    pub(crate) fn iter(&self, positions: Range<u64>) -> ItemIter<'_> {
        let positions = positions.start..positions.end.min(self.len());
        let mut in_use: Option<(usize, Arc<InOrder>)> = None;
        let mut is_over = false;
        Box::new(positions.map_while(move |position| {
            if is_over {
                return None;
            }
            let unit = self.unit_of(position);
            let changes = match in_use.take().filter(|(at, _)| *at == unit) {
                Some((_, changes)) => changes,
                None => match self.unit(unit) {
                    Ok(changes) => changes,
                    Err(error) => {
                        is_over = true;
                        return Some(Err(error));
                    }
                },
            };
            let item = self.item(&changes, unit, position);
            in_use = Some((unit, changes));
            item.map(Ok)
        }))
    }

    /// The level each of the first `signals_max` signals has at `tick`, as the item of a change; a signal that is not known
    /// there is left out.
    pub(crate) fn held(&self, tick: i64, signals_max: u32) -> Result<Vec<EventItem>, StoreError> {
        let signals = u32::try_from(self.bank.shape().signals().len()).unwrap_or(u32::MAX).min(signals_max);
        let chunks = self.bank.chunks();
        let open = self.bank.open().filter(|open| open.start() <= tick);
        let chunk = match (open, chunks.partition_point(|chunk| chunk.first_tick <= tick).checked_sub(1)) {
            (None, Some(unit)) => Some(self.chunk(unit)?),
            _ => None,
        };
        let mut held = Vec::new();
        for signal in 0..signals {
            let mut words = Vec::new();
            let width = self.width(signal);
            let is_known = match (open, &chunk) {
                (Some(open), _) => open_level(open, (signal, width), tick, &mut words),
                (None, Some(chunk)) => chunk_level(chunk, (signal, width), tick, &mut words)?,
                (None, None) => false,
            };
            if is_known {
                held.push(EventItem {
                    ordinal: u64::MAX,
                    start: tick,
                    end: tick,
                    flags: 0,
                    payload: payload(signal, &words),
                    suspect: false,
                });
            }
        }
        Ok(held)
    }
}

/// The ordinal of the first change of unit `unit` of `bank`: a chunk, or the open changes behind the last one.
fn first_ordinal(bank: &BankReader, unit: usize) -> u64 {
    let chunks = bank.chunks();
    chunks
        .get(unit)
        .map_or_else(|| chunks.last().map_or(0, |last| last.end_item()), |chunk| chunk.first_item)
}

/// The changes of `open` that its writer told to be all there.
fn open_changes(bank: &BankReader, open: &OpenBank) -> InOrder {
    let mut all = InOrder::default();
    if open.known_to() > open.start() && stated::is_beginning(bank, bank.chunks().len()) {
        stated::take_open(&mut all, bank.shape(), open);
    }
    for (signal, of) in (0_u32..).zip(bank.shape().signals()) {
        for run in runs(open, signal) {
            let count = run.ticks().partition_point(|tick| *tick < open.known_to());
            all.take(signal, of.width.words(), (run.ticks(), run.levels(), count));
        }
    }
    all.sorted()
}

fn runs(open: &OpenBank, signal: u32) -> impl Iterator<Item = &BankRun> {
    (0_usize..).map_while(move |i| open.run(signal, i))
}

/// Puts the level of `signal` at `tick` into `words`; false where `open` does not know it.
fn open_level(open: &OpenBank, (signal, width): (u32, usize), tick: i64, words: &mut Vec<u64>) -> bool {
    let tick = tick.min(open.known_to().saturating_sub(1));
    let mut level = open.level(signal);
    for run in runs(open, signal) {
        if let Some(last) = run.ticks().partition_point(|at| *at <= tick).checked_sub(1) {
            level = run.levels().part(last, 1, width);
        }
        if run.gap().is_some_and(|(from, _)| from <= tick) {
            level = None;
        }
    }
    level.inspect(|level| push_words(words, *level, width)).is_some()
}

/// Puts the level of `signal` at `tick` into `words`; false where `chunk` does not know it.
fn chunk_level(chunk: &BankChunk, (signal, width): (u32, usize), tick: i64, words: &mut Vec<u64>) -> Result<bool, StoreError> {
    let Some(last) = chunk.stretches(signal).iter().rfind(|stretch| stretch.first <= tick) else {
        let mut level = LevelBuf::default();
        let is_known = chunk.level_at_start(signal, &mut level);
        if is_known {
            push_words(words, level.planes(), width);
        }
        return Ok(is_known);
    };
    if last.is_gap() {
        return Ok(false);
    }
    let mut read = StretchBuf::default();
    chunk.changes(last, &mut read).map_err(damaged)?;
    let at = read.ticks().partition_point(|at| *at <= tick).checked_sub(1);
    let level = at.and_then(|at| read.levels().part(at, 1, width));
    Ok(level.inspect(|level| push_words(words, *level, width)).is_some())
}
