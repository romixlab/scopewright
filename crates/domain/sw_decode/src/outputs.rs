//! The tracks a decoder writes: a run of its own, on the session's clock.
//!
//! Where the input of the decoder broke off, its tracks of messages have a gap, so a decoder that reads them joins nothing
//! over the break. The store refuses an item in a gap, and a message that began before the break may be written after it is
//! known: so a gap waits for the first message that begins behind it.

use crate::pass::{DecodeError, Recipe};
use crate::tracks::{DECODER_DIMENSION, OUTPUT_DIMENSION, decoded_by};
use std::collections::VecDeque;
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{Capture, Captures, EventsTrack, FactRef, RunId, Tick, TickSpan, TrackHints, TrackId};
use sw_decode_api::{Lanes, Shape};
use sw_link::{EngineError, PutOwned};

/// The run a pass writes, shown while it does.
pub(crate) struct Outputs {
    capture: Capture,
    /// By the decoder's list.
    writers: Vec<Writer>,
    /// Which of them have a lane.
    lanes: Lanes,
    /// Where it shows, from its first item on, once it has one.
    shown: Option<Shown>,
}

/// One output's track.
struct Writer {
    track: TrackId,
    events: EventsWriter,
    shape: Shape,
    /// Past the last tick of its items; `None` before the first.
    ended: Option<i64>,
    /// Where its input broke off, not on the track yet; the oldest first.
    breaks: VecDeque<Break>,
}

/// Where the input of a decoder broke off, in ticks of the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Break {
    /// The first tick that nothing is known of.
    pub(crate) from: i64,
    /// Where the input goes on; `None` when only the next item tells.
    pub(crate) to: Option<i64>,
}

/// Most breaks that wait for a message behind them; past it the oldest go, as no message came for so long.
const BREAKS_MAX: usize = 1_024;

impl Writer {
    /// Writes an item, or that a held value is unknown from `start` on: an item without bytes says so.
    fn write(&mut self, (start, end): (Tick, Tick), item: &[u8]) -> Result<(), DecodeError> {
        match self.shape {
            Shape::Spans => {
                self.tell_breaks(start)?;
                self.events.push(start, end, 0, item)?;
                let ended = end.0.max(start.0.saturating_add(1));
                self.ended = Some(self.ended.map_or(ended, |before| before.max(ended)));
            }
            Shape::Held if item.is_empty() => {
                self.events.gap_from(start)?;
            }
            Shape::Held => self.events.push(start, start, 0, item)?,
        }
        Ok(())
    }

    /// Notes that the input broke off; a held value says by itself where it is not known.
    fn break_off(&mut self, at: Break) {
        if self.shape == Shape::Spans && self.breaks.back() != Some(&at) {
            if self.breaks.len() >= BREAKS_MAX {
                self.breaks.pop_front();
            }
            self.breaks.push_back(at);
        }
    }

    /// Writes the breaks before an item that starts at `start` as one gap.
    fn tell_breaks(&mut self, start: Tick) -> Result<(), DecodeError> {
        let is_due = |at: &Break| at.from <= start.0;
        let due = || self.breaks.iter().filter(|at| is_due(at));
        let Some(from) = due().map(|at| at.from).min() else { return Ok(()) };
        if let Some(ended) = self.ended {
            let from = from.max(ended);
            let to = due().map(|at| at.to.unwrap_or(start.0).min(start.0)).max().filter(|to| *to > from);
            let gap = TickSpan::new(Tick(from), Tick(to.unwrap_or(start.0))).filter(|gap| !gap.is_instant());
            // items that overlap leave no room for one: it waits for the next item
            let Some(gap) = gap else { return Ok(()) };
            self.events.gap_over(gap)?;
        }
        self.breaks.retain(|at| !is_due(at));
        Ok(())
    }
}

/// Where a run shows.
struct Shown {
    /// Its puts so far, each with the tracks it shows.
    puts: Vec<(FactRef, Vec<TrackId>)>,
    first: Tick,
    /// The latest end of its items.
    last: Tick,
}

impl Outputs {
    /// Begins a run told by `nonce` with a track for each output of `recipe`; its record names the tracks `read`.
    pub(crate) fn begin(captures: &Captures, recipe: &Recipe, read: (RunId, &[TrackId]), nonce: u64) -> Result<Self, DecodeError> {
        let lanes = recipe.kind.lanes;
        let mut capture = match lanes {
            Lanes::Every => begin_run(captures, read, nonce)?,
            // while it is written, a run shows each of its tracks by itself, unless it is kept back
            Lanes::WithItems => begin_run(&captures.keeping_back(), read, nonce)?,
        };
        let mut writers = Vec::new();
        for output in recipe.kind.about.outputs.iter() {
            let Some(items) = output.item.defined else {
                return Err(DecodeError::ForeignItems { port: output.name.clone().into_owned() });
            };
            capture.carry(items)?;
            let shape = EventsTrack {
                label: &recipe.kind.about.name,
                dimensions: &[(DECODER_DIMENSION, &recipe.name), (OUTPUT_DIMENSION, &output.name)],
                item_crate: items.version,
                item_path: &output.item.path,
                item_wire: items.wire,
                spans: true,
            };
            let (track, events) = match output.shape {
                Shape::Spans => capture.add_events(&shape, TrackHints::default())?,
                Shape::Held => capture.add_held(&shape, TrackHints::default())?,
            };
            writers.push(Writer {
                track,
                events,
                shape: output.shape,
                ended: None,
                breaks: VecDeque::new(),
            });
        }
        Ok(Self { capture, writers, lanes, shown: None })
    }

    pub(crate) fn run(&self) -> RunId {
        self.capture.id()
    }

    /// Notes that the input broke off at each of `breaks`.
    pub(crate) fn break_off(&mut self, breaks: &[Break]) {
        for writer in &mut self.writers {
            for at in breaks {
                writer.break_off(*at);
            }
        }
    }

    /// Writes `puts`, and shows the run from its first item on: each of its tracks, or each once it has an item, as its
    /// decoder asks.
    pub(crate) fn write(&mut self, captures: &Captures, puts: &[PutOwned]) -> Result<(), DecodeError> {
        for put in puts {
            let start = Tick(put.start.get());
            // a decoder may say an end before its start
            let end = start.max(Tick(put.end.get()));
            let writer = self
                .writers
                .get_mut(usize::from(put.port))
                .ok_or(EngineError::UnknownOutput("a port it lacks".to_owned()))?;
            writer.write((start, end), &put.item)?;
            let track = writer.track;
            let shown = self.shown.get_or_insert(Shown { puts: Vec::new(), first: start, last: end });
            shown.last = shown.last.max(end);
            let has_lane = match self.lanes {
                Lanes::Every => !shown.puts.is_empty(),
                Lanes::WithItems => shown.puts.iter().any(|(_, tracks)| tracks.contains(&track)),
            };
            if !has_lane {
                let first = shown.first;
                self.show(captures, (track, first))?;
            }
        }
        Ok(())
    }

    /// Shows `track`, which has an item, from `first` on, and with it each other where every track has a lane.
    fn show(&mut self, captures: &Captures, (track, first): (TrackId, Tick)) -> Result<(), DecodeError> {
        let tracks = match self.lanes {
            Lanes::Every => self.tracks(),
            Lanes::WithItems => vec![track],
        };
        let put = captures.show_open(self.run(), &tracks, (captures.clock().key(), first))?;
        if let Some(shown) = &mut self.shown {
            shown.puts.push((put, tracks));
        }
        Ok(())
    }

    /// Ends the run and shows it over what it holds alone, by one put.
    pub(crate) fn close(self, captures: &Captures) -> Result<(), DecodeError> {
        let run = self.run();
        drop(self.writers);
        self.capture.close()?;
        let Some(Shown { puts, first, last }) = self.shown else {
            return Ok(());
        };
        let tracks: Vec<TrackId> = puts.iter().flat_map(|(_, tracks)| tracks).copied().collect();
        // the end of a span is past its last tick
        if let Some(span) = TickSpan::new(first, Tick(last.0.saturating_add(1))) {
            captures.show_over(run, &tracks, (captures.clock().key(), span))?;
        }
        for (put, tracks) in puts {
            captures.withdraw(put, &tracks)?;
        }
        Ok(())
    }

    /// Its tracks, by the decoder's list, those without a lane too.
    pub(crate) fn tracks(&self) -> Vec<TrackId> {
        self.writers.iter().map(|writer| writer.track).collect()
    }
}

/// Begins a run told by `nonce` whose record names the `tracks` of run `read`. Of another decoder's output it names what that one
/// read: that output goes when its decoder is detached, and a store takes no run over whose input it does not know.
fn begin_run(captures: &Captures, (read, tracks): (RunId, &[TrackId]), nonce: u64) -> Result<Capture, DecodeError> {
    let store = captures.store();
    let described = store.described(read)?;
    if tracks.iter().all(|track| described.track_by_id(*track).and_then(decoded_by).is_none()) {
        return Ok(captures.begin_from(nonce, (read, tracks))?);
    }
    let record = store.run_record(read)?;
    let first = record.inputs.first().filter(|first| store.described(first.run).is_ok());
    let Some(first) = first else { return Ok(captures.begin(nonce)?) };
    let tracks: Vec<TrackId> = first.tracks.iter().map(|track| track.identity.id()).collect();
    Ok(captures.begin_from(nonce, (first.run, &tracks))?)
}
