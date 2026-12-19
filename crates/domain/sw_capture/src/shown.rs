//! Closed runs shown over their tracks: a put names such a run, so a view keeps its lanes once its writer is gone,
//! as it does for a sound file opened into the session (FILE-2).

use crate::{CaptureError, Captures};
use eventfull_core::{ClockSpan, FactRef, Refusal, RunId, Shows, TrackId};
use eventfull_store::{Aborted, StoreError};
use eventfull_time::{Tick, TickSpan};

impl Captures {
    /// Shows closed run `run` over every track it holds, in place of what showed there before.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the put: an aborted or hidden run.
    pub fn show(&self, run: RunId) -> Result<(), CaptureError> {
        self.store().set_current(run)?;
        Ok(())
    }

    /// Shows closed run `run` over track `track` from `start` to `end` on the session's clock alone, over what showed
    /// there before; around it, the layers below still show (FILE-4).
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the put: an aborted or hidden run, or a track it does not hold. A
    /// span that ends before it starts shows the run over the whole track.
    pub fn show_over(&self, run: RunId, track: TrackId, (start, end): (i64, i64)) -> Result<(), CaptureError> {
        let range = TickSpan::new(Tick(start), Tick(end)).map(|span| ClockSpan { clock: self.clock().key(), span });
        self.store().put(run, &[track], range, Aborted::Refuse)?;
        Ok(())
    }

    /// Takes back every put that shows `run`, those a later put hides included, so the store may hide it.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot be read or refuses a withdrawal.
    pub fn unshow(&self, run: RunId) -> Result<(), CaptureError> {
        let snap = self.store().snapshot()?;
        let mut puts: Vec<(FactRef, Vec<TrackId>)> = Vec::new();
        for track in snap.layers.keys() {
            for layer in self.store().stack(*track).iter().filter(|layer| layer.run == run) {
                let Shows::Put(put) = layer.by else { continue };
                match puts.iter_mut().find(|(known, _)| *known == put) {
                    Some((_, tracks)) => tracks.push(*track),
                    None => puts.push((put, vec![*track])),
                }
            }
        }
        for (put, tracks) in puts {
            self.store().withdraw(put, &tracks)?;
        }
        Ok(())
    }

    /// Takes back every put that shows `run`, then hides it: its bytes stay in the store, nothing shows it. An
    /// unsaved run is discarded instead, its puts with it, and its RAM let go; one saved since is only taken back.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot be read, or refuses a withdrawal, the hiding or the discard: an
    /// unsaved run still written.
    pub fn drop_run(&self, run: RunId) -> Result<(), CaptureError> {
        if self.store().is_unsaved(run) {
            self.store().discard_run(run)?;
            return Ok(());
        }
        self.unshow(run)?;
        match self.store().delete_run(run) {
            // A run kept by a save of its own lies in a project the store references: nothing shows it now.
            Err(StoreError::Project(Refusal::WrittenElsewhere { .. })) | Ok(()) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}
