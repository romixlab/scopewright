//! The tracks a decoder writes: a run of its own, on the session's clock.

use crate::pass::{DecodeError, Recipe};
use crate::tracks::{DECODER_DIMENSION, OUTPUT_DIMENSION};
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{Capture, Captures, EventsTrack, FactRef, RunId, Tick, TickSpan, TrackHints, TrackId};
use sw_link::{EngineError, PutOwned};

/// The run a pass writes, shown while it does.
pub(crate) struct Outputs {
    capture: Capture,
    /// By the decoder's list.
    writers: Vec<(TrackId, EventsWriter)>,
    /// The put that shows it from its first item on, once it has one.
    shown: Option<Shown>,
}

/// Where a run shows.
struct Shown {
    put: FactRef,
    first: Tick,
    /// The latest end of its items.
    last: Tick,
}

impl Outputs {
    /// Begins a run told by `nonce` with a track for each output of `recipe`.
    pub(crate) fn begin(captures: &Captures, recipe: &Recipe, nonce: u64) -> Result<Self, DecodeError> {
        let mut capture = captures.begin(nonce)?;
        let mut writers = Vec::new();
        for output in recipe.kind.about.outputs.iter() {
            let shape = EventsTrack {
                label: &recipe.kind.about.name,
                dimensions: &[(DECODER_DIMENSION, &recipe.name), (OUTPUT_DIMENSION, &output.name)],
                item_crate: sw_items::ITEMS_VERSION,
                item_path: &output.item.path,
                item_wire: sw_items::WIRE,
                spans: true,
            };
            writers.push(capture.add_events(&shape, TrackHints::default())?);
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
            let (_, writer) = self
                .writers
                .get_mut(usize::from(put.port))
                .ok_or(EngineError::UnknownOutput("a port it lacks".to_owned()))?;
            writer.push(start, end, 0, &put.item)?;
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
        self.writers.iter().map(|(track, _)| *track).collect()
    }
}
