//! The levels of some pins, merged by time (GPIO-3).
//!
//! The edges of the pins are read in pieces and give the changes of their levels. Every signal has a level at the start of
//! the span. A level is not recorded before the first edge and wherever nothing was recorded; it is never carried over a
//! gap, and one that began before the span is not looked up. A bank of signals gives a signal for each of its wires, and
//! knows what each was at the start of the span. A wire that is neither 0 nor 1 is not recorded in the file.

mod bank;

use crate::lane::{self, LaneEntry, LaneReader, item_type};
use crate::{OpenError, Opened, Origin, about};
use bank::{BankLevels, signals_of};
use eventfull_export_host::api::{DataOwned, Level, LevelsOwned, ShapeOwned, TrackOwned};
use eventfull_export_host::{Source, SourceError};
use eventfull_store::StoreError;
use eventfull_time::TickSpan;
use sw_api_types::TrackId;
use sw_capture::{Captures, DEVICE_DIMENSION};
use sw_exports_api::{ExportRefused, LevelsExportOwned};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_gpio::IoPinEvent;
use ww_tape::TrackDefOwned;

/// Most changes of a block.
const BLOCK_CHANGES_MAX: usize = 4096;
/// Half of the clock's range: no recording ends there, one that goes on has no end.
const NO_END: i64 = i64::MAX / 2;
/// Why a track has no levels.
const NO_LEVELS: &str = "Levels need digital signals or the edges of a pin. Export items such as bytes to a table, for example as CSV.";
/// Why a bank of more wires than a block can name has no levels.
const TOO_MANY: &str = "It has more than 65,535 wires. Export its changes as items.";
/// Most signals of an export: a block names each by 16 bits.
const SIGNALS_MAX: usize = u16::MAX as usize;

/// Why `track` is not exported as levels; `None`: it can.
pub(crate) fn off(captures: &Captures, track: TrackId) -> Option<&'static str> {
    if !about::is(captures, track, is_levels) {
        return Some(NO_LEVELS);
    }
    (!about::is(captures, track, |def| width(def) <= SIGNALS_MAX)).then_some(TOO_MANY)
}

/// Whether the lanes `asked` names hold edges.
pub(crate) fn check(captures: &Captures, asked: &LevelsExportOwned) -> Result<(), OpenError> {
    defs(captures, asked).map(|_| ())
}

/// The definitions of the lanes `asked` names, of no more signals than a block can name.
fn defs(captures: &Captures, asked: &LevelsExportOwned) -> Result<Vec<TrackDefOwned>, OpenError> {
    let defs = about::defs(captures, &asked.tracks, is_levels)?;
    let signals = defs.iter().map(width).fold(0, usize::saturating_add);
    if signals > SIGNALS_MAX {
        return Err(OpenError::Refused(ExportRefused::Unfit));
    }
    Ok(defs)
}

/// Whether a track holds digital signals or the edges of a pin.
fn is_levels(def: &TrackDefOwned) -> bool {
    lane::is_bank(def) || item_type(def) == Some(("ww_gpio", "IoPinEvent"))
}

/// The signals a track gives: 1 for a pin, the wires of a bank.
fn width(def: &TrackDefOwned) -> usize {
    signals_of(def).map_or(1, |bank| {
        let wires = bank.signals.iter().map(|signal| usize::try_from(signal.width.0).unwrap_or(usize::MAX));
        wires.fold(0, usize::saturating_add)
    })
}

/// The levels `asked` names in `captures`, which come from `origin`.
pub(crate) fn open(captures: &Captures, asked: &LevelsExportOwned, origin: &Origin) -> Result<Opened, OpenError> {
    let defs = defs(captures, asked)?;
    let labels: Vec<String> = asked.tracks.iter().zip(&defs).map(|(track, def)| about::name(captures, track.track, def)).collect();
    let span = about::span(asked.span)?;
    let tracks = about::ids(&asked.tracks);
    let reach = lane::lanes(captures, &tracks, span).map_err(OpenError::Lane)?.span();
    let lanes = || Merged::open(captures, tracks.iter().copied().zip(&defs), reach);
    let (start, mut end) = (reach.start().0, reach.end().0);
    if end > NO_END {
        end = last(lanes()?, start)?;
    }
    let signals = names(&defs);
    let track = TrackOwned {
        name: labels.join(", "),
        source: origin.file.clone().unwrap_or_default(),
        clock: about::clock(captures),
        facts: about::facts(&labels, span, origin),
        shape: ShapeOwned::Levels { signals: signals.clone(), changes: None, end },
    };
    let levels = Levels {
        now: vec![Level::NotRecorded; signals.len()],
        opening: Some(start),
        at: start,
        end,
        track,
        lanes: lanes()?,
    };
    Ok(Opened::of(format!("{} levels", labels.join(", ")), Box::new(levels)))
}

/// The name of each signal: its lane's or its own in a bank, after its device where the lanes are of several.
fn names(defs: &[TrackDefOwned]) -> Vec<String> {
    let device = |def: &TrackDefOwned| about::dimension(def, DEVICE_DIMENSION).unwrap_or_default().to_owned();
    let several = defs.windows(2).any(|pair| matches!(pair, [a, b] if device(a) != device(b)));
    let named = |def: &TrackDefOwned| {
        let of = device(def);
        let before = if several && !of.is_empty() {
            format!("{of}.")
        } else {
            String::new()
        };
        let own = match signals_of(def) {
            Some(signals) => bank::wires(signals).collect(),
            None => vec![def.label.clone()],
        };
        own.into_iter().map(move |name| format!("{before}{name}"))
    };
    defs.iter().flat_map(named).collect()
}

/// Up to where the levels of a recording that goes on are known: one tick past its last change so far, or past `start`
/// without one, so that the last level has a width. The contract names the end before the first change, so the lanes are
/// read once for it.
fn last(mut lanes: Merged, start: i64) -> Result<i64, OpenError> {
    let mut last = start;
    while let Some(change) = lanes.next().map_err(OpenError::Store)? {
        last = last.max(change.at);
    }
    Ok(last.saturating_add(1))
}

/// From a time on a signal is at a level.
struct Change {
    at: i64,
    /// The signal's number among those of the export.
    signal: usize,
    /// It can be the level the signal had already.
    level: Level,
}

/// What gives the changes of a lane, or of several, in order of time.
trait Changes {
    /// The next change; `None` at the end.
    fn next(&mut self) -> Result<Option<Change>, StoreError>;
}

/// The edges of a pin as changes.
struct Pin {
    signal: usize,
    lane: LaneReader,
}

impl Changes for Pin {
    fn next(&mut self) -> Result<Option<Change>, StoreError> {
        while let Some(entry) = self.lane.next_entry()? {
            if let Some(level) = level_from(&entry) {
                return Ok(Some(Change { at: entry.start().0, signal: self.signal, level }));
            }
        }
        Ok(None)
    }
}

/// The changes of several lanes, each with its next one.
struct Merged(Vec<(Box<dyn Changes>, Option<Change>)>);

impl Merged {
    /// The lanes of `tracks` over `span`, their signals numbered one lane after the other.
    fn open<'d>(
        captures: &Captures,
        tracks: impl Iterator<Item = (TrackId, &'d TrackDefOwned)>,
        span: TickSpan,
    ) -> Result<Self, OpenError> {
        let (mut first, mut lanes) = (0, Vec::new());
        for (track, def) in tracks {
            let mut lane: Box<dyn Changes> = match signals_of(def) {
                Some(bank) => Box::new(BankLevels::open(captures, (track, bank), (first, span))?),
                None => Box::new(Pin {
                    signal: first,
                    lane: lane::lane(captures, track, Some(span)).map_err(OpenError::Lane)?,
                }),
            };
            let next = lane.next().map_err(OpenError::Store)?;
            lanes.push((lane, next));
            first += width(def);
        }
        Ok(Self(lanes))
    }
}

impl Changes for Merged {
    /// Of two lanes that change together the one named first goes first.
    fn next(&mut self) -> Result<Option<Change>, StoreError> {
        let waiting = self.0.iter_mut().filter(|(_, next)| next.is_some());
        let Some((lane, next)) = waiting.min_by_key(|(_, next)| next.as_ref().map(|change| change.at)) else {
            return Ok(None);
        };
        let after = lane.next()?;
        Ok(core::mem::replace(next, after))
    }
}

/// The changes of the levels of some signals, read in pieces.
struct Levels {
    track: TrackOwned,
    lanes: Merged,
    /// The level of each signal now.
    now: Vec<Level>,
    /// The start of the span, until the levels there are given.
    opening: Option<i64>,
    /// Where the reading got.
    at: i64,
    /// No change after it is given.
    end: i64,
}

impl Source for Levels {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        let mut block = LevelsOwned { ticks: Vec::new(), signals: Vec::new(), levels: Vec::new() };
        while block.ticks.len() < BLOCK_CHANGES_MAX {
            let Some(change) = self.lanes.next()? else { break };
            self.at = self.at.max(change.at);
            if self.opening.is_some_and(|start| self.at > start) {
                self.open_span(&mut block)?;
            }
            if self.at > self.end {
                break;
            }
            self.take(&mut block, &change)?;
        }
        // no change lay past the start of the span
        self.open_span(&mut block)?;
        Ok((!block.ticks.is_empty()).then_some(DataOwned::Levels(block)))
    }
}

impl Levels {
    /// Follows `change`, and adds it to `block` once the start of the span is given.
    fn take(&mut self, block: &mut LevelsOwned, change: &Change) -> Result<(), SourceError> {
        let Change { signal, level, .. } = *change;
        // A change that is none, as an edge missed before it leaves one.
        let Some(now) = self.now.get_mut(signal).filter(|now| **now != level) else {
            return Ok(());
        };
        *now = level;
        if self.opening.is_none() {
            add(block, self.at, signal, level)?;
        }
        Ok(())
    }

    /// Gives the level of every signal at the start of the span, once.
    fn open_span(&mut self, block: &mut LevelsOwned) -> Result<(), SourceError> {
        let Some(start) = self.opening.take() else { return Ok(()) };
        for (signal, level) in self.now.iter().enumerate() {
            add(block, start, signal, *level)?;
        }
        Ok(())
    }
}

/// Adds to `block` that `signal` is at `level` from `tick` on.
fn add(block: &mut LevelsOwned, tick: i64, signal: usize, level: Level) -> Result<(), SourceError> {
    block.signals.push(u16::try_from(signal)?);
    block.ticks.push(tick);
    block.levels.push(level);
    Ok(())
}

/// The level from `entry` on; `None` where it tells nothing of it. An item that does not read leaves it unknown.
fn level_from(entry: &LaneEntry) -> Option<Level> {
    let LaneEntry::Item(item) = entry else {
        return Some(Level::NotRecorded);
    };
    match IoPinEvent::from_ww_bytes_owned(&item.payload) {
        Ok(IoPinEvent::RisingEdge) => Some(Level::High),
        Ok(IoPinEvent::FallingEdge) => Some(Level::Low),
        Ok(IoPinEvent::Custom(_)) => None,
        Err(_) => Some(Level::NotRecorded),
    }
}
