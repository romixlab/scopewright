//! The tracks a decoder writes: a run of its own, on the session's clock.

use crate::pass::{DecodeError, Recipe};
use crate::tracks::{DECODER_DIMENSION, OUTPUT_DIMENSION};
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{Capture, Captures, EventsTrack, FactRef, RunId, Tick, TickSpan, TrackHints, TrackId};
use sw_decode_api::Shape;
use sw_link::{EngineError, PutOwned};

/// The run a pass writes, shown while it does.
pub(crate) struct Outputs {
    capture: Capture,
    /// By the decoder's list.
    writers: Vec<Writer>,
    /// The put that shows it from its first item on, once it has one.
    shown: Option<Shown>,
}

/// One output's track.
struct Writer {
    track: TrackId,
    events: EventsWriter,
    shape: Shape,
}

impl Writer {
    /// Writes an item, or that a held value is unknown from `start` on: an item without bytes says so.
    fn write(&mut self, (start, end): (Tick, Tick), item: &[u8]) -> Result<(), DecodeError> {
        match self.shape {
            Shape::Spans => self.events.push(start, end, 0, item)?,
            Shape::Held if item.is_empty() => {
                self.events.gap_from(start)?;
            }
            Shape::Held => self.events.push(start, start, 0, item)?,
        }
        Ok(())
    }
}

/// Where a run shows.
struct Shown {
    put: FactRef,
    first: Tick,
    /// The latest end of its items.
    last: Tick,
}

impl Outputs {
    /// Begins a run told by `nonce` with a track for each output of `recipe`; its record names the tracks `read`.
    pub(crate) fn begin(captures: &Captures, recipe: &Recipe, read: (RunId, &[TrackId]), nonce: u64) -> Result<Self, DecodeError> {
        let mut capture = captures.begin_from(nonce, read)?;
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
            writers.push(Writer { track, events, shape: output.shape });
        }
        Ok(Self { capture, writers, shown: None })
    }

    pub(crate) fn run(&self) -> RunId {
        self.capture.id()
    }

    /// Writes `puts`, and shows the run from its first item on.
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
            if let Some(shown) = &mut self.shown {
                shown.last = shown.last.max(end);
            } else {
                let put = captures.show_open(self.run(), &self.tracks(), (captures.clock().key(), start))?;
                self.shown = Some(Shown { put, first: start, last: end });
            }
        }
        Ok(())
    }

    /// Ends the run and shows it over what it holds alone.
    pub(crate) fn close(self, captures: &Captures) -> Result<(), DecodeError> {
        let (run, tracks) = (self.run(), self.tracks());
        drop(self.writers);
        self.capture.close()?;
        let Some(Shown { put, first, last }) = self.shown else {
            return Ok(());
        };
        // the end of a span is past its last tick
        if let Some(span) = TickSpan::new(first, Tick(last.0.saturating_add(1))) {
            captures.show_over(run, &tracks, (captures.clock().key(), span))?;
        }
        captures.withdraw(put, &tracks)?;
        Ok(())
    }

    fn tracks(&self) -> Vec<TrackId> {
        self.writers.iter().map(|writer| writer.track).collect()
    }
}
