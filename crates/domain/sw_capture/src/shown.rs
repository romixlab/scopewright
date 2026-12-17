//! Closed runs shown over their tracks: a put names such a run, so a view keeps its lanes once its writer is gone,
//! as it does for a sound file opened into the session (FILE-2).

use crate::{CaptureError, Captures};
use eventfull_core::{FactRef, RunId, Shows, TrackId};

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

    /// Takes back every put that shows `run`, so the store may hide it.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot be read or refuses a withdrawal.
    pub fn unshow(&self, run: RunId) -> Result<(), CaptureError> {
        let snap = self.store().snapshot()?;
        let mut puts: Vec<(FactRef, Vec<TrackId>)> = Vec::new();
        for (track, layers) in &snap.layers {
            for layer in layers.iter().filter(|layer| layer.run == run) {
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

    /// Takes back every put that shows `run`, then hides it: its bytes stay in the store, nothing shows it.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot be read, or refuses a withdrawal or the hiding.
    pub fn drop_run(&self, run: RunId) -> Result<(), CaptureError> {
        self.unshow(run)?;
        self.store().delete_run(run)?;
        Ok(())
    }
}
