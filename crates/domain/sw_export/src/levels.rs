//! The levels of some pins, merged by time (GPIO-3).
//!
//! The edges of the pins are read in pieces and give the changes of their levels. Every signal has a level at the start of
//! the span. A level is not recorded before the first edge and wherever nothing was recorded; it is never carried over a
//! gap, and one that began before the span is not looked up.

use crate::{OpenError, Opened, Origin, about};
use eventfull_export_host::api::{DataOwned, Level, LevelsOwned, ShapeOwned, TrackOwned};
use eventfull_export_host::{Source, SourceError};
use sw_api_types::TrackId;
use sw_capture::lane::{self, LaneEntry, LanesReader, item_type};
use sw_capture::{Captures, DEVICE_DIMENSION};
use sw_session_api::LevelsExportOwned;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_gpio::IoPinEvent;
use ww_tape::TrackDefOwned;

/// Most changes of a block.
const BLOCK_CHANGES_MAX: usize = 4096;
/// Half of the clock's range: no recording ends there, one that goes on has no end.
const NO_END: i64 = i64::MAX / 2;
/// Why a track has no levels.
const NO_LEVELS: &str = "Levels need the edges of a pin. Export items such as bytes to a table, for example as CSV.";

/// Why `track` is not exported as levels; `None`: it can.
pub(crate) fn off(captures: &Captures, track: TrackId) -> Option<&'static str> {
    (!about::is(captures, track, is_levels)).then_some(NO_LEVELS)
}

/// Whether the lanes `asked` names hold edges.
pub(crate) fn check(captures: &Captures, asked: &LevelsExportOwned) -> Result<(), OpenError> {
    about::defs(captures, &asked.tracks, is_levels).map(|_| ())
}

/// Whether the items of a track are edges of a pin.
fn is_levels(def: &TrackDefOwned) -> bool {
    item_type(def) == Some(("ww_gpio", "IoPinEvent"))
}

/// The levels `asked` names in `captures`, which come from `origin`.
pub(crate) fn open(captures: &Captures, asked: &LevelsExportOwned, origin: &Origin) -> Result<Opened, OpenError> {
    let defs = about::defs(captures, &asked.tracks, is_levels)?;
    let labels: Vec<String> = asked.tracks.iter().zip(&defs).map(|(track, def)| about::name(captures, track.track, def)).collect();
    let span = about::span(asked.span)?;
    let lanes = || lane::lanes(captures, &about::ids(&asked.tracks), span).map_err(OpenError::Lane);
    let reader = lanes()?;
    let (start, mut end) = (reader.span().start().0, reader.span().end().0);
    if end > NO_END {
        end = last(lanes()?, start)?;
    }
    let track = TrackOwned {
        name: labels.join(", "),
        source: origin.file.clone().unwrap_or_default(),
        clock: about::clock(captures),
        facts: about::facts(&labels, span, origin),
        shape: ShapeOwned::Levels { signals: names(&defs), changes: None, end },
    };
    let levels = Levels {
        now: vec![Level::NotRecorded; defs.len()],
        opening: Some(start),
        at: start,
        end,
        track,
        lanes: reader,
    };
    Ok(Opened::of(format!("{} levels", labels.join(", ")), Box::new(levels)))
}

/// The name of each signal: its lane's, after its device where the pins are of several.
fn names(defs: &[TrackDefOwned]) -> Vec<String> {
    let device = |def: &TrackDefOwned| about::dimension(def, DEVICE_DIMENSION).unwrap_or_default().to_owned();
    let several = defs.windows(2).any(|pair| matches!(pair, [a, b] if device(a) != device(b)));
    let name = |def: &TrackDefOwned| match device(def) {
        of if several && !of.is_empty() => format!("{of}.{}", def.label),
        _ => def.label.clone(),
    };
    defs.iter().map(name).collect()
}

/// Up to where the levels of a recording that goes on are known: one tick past its last change so far, or past `start`
/// without one, so that the last level has a width. The contract names the end before the first change, so the lanes are
/// read once for it.
fn last(mut lanes: LanesReader, start: i64) -> Result<i64, OpenError> {
    let mut last = start;
    while let Some((_, entry)) = lanes.next_entry().map_err(OpenError::Store)? {
        last = last.max(entry.start().0);
    }
    Ok(last.saturating_add(1))
}

/// The changes of the levels of some pins, read in pieces.
struct Levels {
    track: TrackOwned,
    lanes: LanesReader,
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
            let Some((signal, entry)) = self.lanes.next_entry()? else { break };
            self.at = self.at.max(entry.start().0);
            if self.opening.is_some_and(|start| self.at > start) {
                self.open_span(&mut block)?;
            }
            if self.at > self.end {
                break;
            }
            self.take(&mut block, signal, &entry)?;
        }
        // no entry lay past the start of the span
        self.open_span(&mut block)?;
        Ok((!block.ticks.is_empty()).then_some(DataOwned::Levels(block)))
    }
}

impl Levels {
    /// Follows `entry` of `signal`, and adds its change to `block` once the start of the span is given.
    fn take(&mut self, block: &mut LevelsOwned, signal: usize, entry: &LaneEntry) -> Result<(), SourceError> {
        let Some(level) = level_from(entry) else { return Ok(()) };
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
