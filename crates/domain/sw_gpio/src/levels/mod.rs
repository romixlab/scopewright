//! Digital lanes as levels over time (GPIO-3): what a format of level changes, such as a VCD, is given.
//!
//! [Levels] reads the edges of some pins in pieces, merged by time, and gives the changes of their levels. A level is
//! unknown before the first edge and wherever nothing was recorded; it is never carried over a gap.

mod vcd;

use core::ops::ControlFlow;
use eventfull_export_base::{ExportError, Fact, FormatInfo, Loss, Output, Progress, TimeBase, to_file};
use std::path::Path;
use sw_capture::eventfull_store::StoreError;
use sw_capture::{CaptureError, Captures, LaneEntry, LanesReader, Tick, TickSpan, TrackId, item_type};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_gpio::IoPinEvent;
use ww_tape::TrackDefOwned;

/// Most signals written together.
pub const LEVEL_SIGNALS_MAX: usize = 64;

/// The level of a signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignalLevel {
    /// Low.
    Low,
    /// High.
    High,
    /// Not known: no edge told it yet, or nothing was recorded.
    Unknown,
}

/// A signal changes its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    /// The signal, a place in [LevelsHead::signals].
    pub signal: usize,
    /// When, in ticks of [LevelsHead::time], within [LevelsHead::span].
    pub at: Tick,
    /// The level from then on; never the one it had.
    pub level: SignalLevel,
}

/// A signal of [LevelsHead].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    /// Its name, as its lane is called.
    pub name: String,
    /// The device it is a pin of, by its role; empty for a signal of none.
    pub scope: String,
}

/// What an export of levels holds. It is known before the first change.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelsHead {
    /// The export's name.
    pub title: String,
    /// The signals. Each is [SignalLevel::Unknown] from the start of the span until its first change.
    pub signals: Vec<Signal>,
    /// What a tick of a change is, and the date it counts from, where there is one.
    pub time: TimeBase,
    /// The span the changes are from.
    pub span: TickSpan,
    /// Where it is from.
    pub facts: Vec<Fact>,
}

/// What a caller says of an export of levels; the lanes give the rest of its head.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelsOrigin {
    /// [LevelsHead::title].
    pub title: String,
    /// [LevelsHead::signals], in the order of the tracks.
    pub signals: Vec<Signal>,
    /// [LevelsHead::time].
    pub time: TimeBase,
    /// [LevelsHead::facts].
    pub facts: Vec<Fact>,
}

/// A format levels are written in.
pub trait LevelFormat: Send + Sync {
    /// What it is called and good for.
    fn info(&self) -> &'static FormatInfo;

    /// What it does not hold exactly of levels with `head`, told before anything is written.
    fn losses(&self, head: &LevelsHead) -> Vec<Loss>;

    /// Begins a file to `out`.
    ///
    /// # Errors
    ///
    /// [ExportError] when the head does not fit the format or is not written.
    fn begin<'a>(&self, head: &'a LevelsHead, out: Box<dyn Output + 'a>) -> Result<Box<dyn LevelWriter + 'a>, ExportError>;
}

/// Levels being written.
pub trait LevelWriter {
    /// Writes a change. They come in order of time, several at one tick in the order of their signals.
    ///
    /// # Errors
    ///
    /// [ExportError] when it is not written.
    fn change(&mut self, change: Change) -> Result<(), ExportError>;

    /// Ends the file at tick `end`, up to which the last levels hold, and flushes it.
    ///
    /// # Errors
    ///
    /// [ExportError] when the end is not written.
    fn finish(self: Box<Self>, end: Tick) -> Result<(), ExportError>;
}

/// Whether the items of a track are edges of a pin.
pub fn is_levels(def: &TrackDefOwned) -> bool {
    item_type(def) == Some(("ww_gpio", "IoPinEvent"))
}

/// The changes of the levels of some pins, read in pieces.
#[derive(Debug)]
pub struct Levels {
    head: LevelsHead,
    lanes: LanesReader,
    /// The level of each signal now.
    now: Vec<SignalLevel>,
    /// Where the reading got.
    at: Tick,
}

impl Levels {
    /// The levels of the lanes of `tracks` over `span` of session time; all they show for `None`.
    ///
    /// # Errors
    ///
    /// [CaptureError] when a lane does not read.
    pub fn open(captures: &Captures, tracks: &[TrackId], span: Option<TickSpan>, origin: LevelsOrigin) -> Result<Self, CaptureError> {
        let lanes = captures.lanes(tracks, span)?;
        let LevelsOrigin { title, signals, time, facts } = origin;
        let head = LevelsHead { title, signals, time, span: lanes.span(), facts };
        Ok(Self {
            now: vec![SignalLevel::Unknown; tracks.len()],
            at: head.span.start(),
            head,
            lanes,
        })
    }

    /// What the export holds.
    pub fn head(&self) -> &LevelsHead {
        &self.head
    }

    /// The next change, in order of time; `None` at the end.
    ///
    /// # Errors
    ///
    /// [StoreError] when a part of a lane does not load.
    pub fn next_change(&mut self) -> Result<Option<Change>, StoreError> {
        while let Some((signal, entry)) = self.lanes.next_entry()? {
            self.at = self.at.max(entry.start());
            let Some(level) = level_from(&entry) else { continue };
            let Some(now) = self.now.get_mut(signal) else { continue };
            if *now != level {
                *now = level;
                return Ok(Some(Change { signal, at: self.at, level }));
            }
        }
        Ok(None)
    }

    /// Up to where the levels are known once every change is read: the end of the span, or the last change of a
    /// recording that goes on.
    fn end(&self) -> Tick {
        let end = self.head.span.end();
        // Half of the clock's range: no recording ends there, one that goes on has no end.
        if end.0 > i64::MAX / 2 { self.at } else { end }
    }
}

/// The level from `entry` on; `None` where it tells nothing of it. An item that does not read leaves it unknown.
fn level_from(entry: &LaneEntry) -> Option<SignalLevel> {
    let LaneEntry::Item(item) = entry else {
        return Some(SignalLevel::Unknown);
    };
    match IoPinEvent::from_ww_bytes_owned(&item.payload) {
        Ok(IoPinEvent::RisingEdge) => Some(SignalLevel::High),
        Ok(IoPinEvent::FallingEdge) => Some(SignalLevel::Low),
        Ok(IoPinEvent::Custom(_)) => None,
        Err(_) => Some(SignalLevel::Unknown),
    }
}

/// Writes `levels` as `format` to the file at `path`, over one that is there; the file appears whole at the end. `pace`
/// is called at each write to the disk and stops the export with `Break`.
///
/// # Errors
///
/// [ExportError::Stopped] when `pace` stopped it; else what failed.
pub fn export_levels(
    levels: &mut Levels,
    format: &dyn LevelFormat,
    path: &Path,
    pace: &(dyn Fn(Progress) -> ControlFlow<()> + Sync),
) -> Result<(), ExportError> {
    let head = levels.head.clone();
    to_file(path, pace, |out| {
        let mut writer = format.begin(&head, out)?;
        while let Some(change) = levels.next_change().map_err(|error| ExportError::Source(Box::new(error)))? {
            writer.change(change)?;
        }
        writer.finish(levels.end())
    })
}
