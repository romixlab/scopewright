//! Closed runs shown over their tracks: a put names such a run, so a view keeps its lanes once its writer is gone,
//! as it does for a sound file opened into the session (FILE-2).

use crate::{CaptureError, Captures};
use eventfull_core::{ClockSpan, FactRef, Refusal, RunId, Shows, TrackId};
use eventfull_store::{Aborted, StoreError};
use eventfull_time::{ClockKey, Tick, TickSpan};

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

    /// Shows run `run` over `tracks` over `span` of clock `clock` alone, over what showed there before; around it, the
    /// layers below still show (FILE-4). On the run's own clock, the span moves with the run.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the put: an aborted or hidden run, or a track it does not hold.
    pub fn show_over(&self, run: RunId, tracks: &[TrackId], at: (ClockKey, TickSpan)) -> Result<(), CaptureError> {
        self.put_over(run, tracks, at, Aborted::Refuse)
    }

    /// [Self::show_over] of a recording that may have stopped without closing, as a crash leaves it: what it holds is
    /// shown, whatever its last open chunks lost.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the put: a hidden run, or a track it does not hold.
    pub fn show_left(&self, run: RunId, tracks: &[TrackId], at: (ClockKey, TickSpan)) -> Result<(), CaptureError> {
        self.put_over(run, tracks, at, Aborted::Allow)
    }

    /// Puts `run` over `tracks` over `span` of clock `clock` alone; `aborted` says whether an aborted run may show.
    fn put_over(&self, run: RunId, tracks: &[TrackId], (clock, span): (ClockKey, TickSpan), aborted: Aborted) -> Result<(), CaptureError> {
        self.store().put(run, tracks, Some(ClockSpan { clock, span }), aborted)?;
        Ok(())
    }

    /// Shows run `run` over `tracks` from tick `since` of clock `clock` on, with no end, while its stream records
    /// there; gives the put, for [Captures::withdraw] once the stream stops.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the put: an aborted or hidden run, or a track it does not hold.
    pub fn show_open(&self, run: RunId, tracks: &[TrackId], (clock, since): (ClockKey, Tick)) -> Result<FactRef, CaptureError> {
        let span = TickSpan::new(since, Tick(i64::MAX)).expect("no tick lies past i64::MAX");
        Ok(self.store().put(run, tracks, Some(ClockSpan { clock, span }), Aborted::Refuse)?)
    }

    /// Takes back put `put` over `tracks`: what showed below it shows again.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the withdrawal.
    pub fn withdraw(&self, put: FactRef, tracks: &[TrackId]) -> Result<(), CaptureError> {
        Ok(self.store().withdraw(put, tracks)?)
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
