//! An analysis's input while it is still written, such as a recording: a job that read all of it waits here for more.
//!
//! A series' samples count as soon as its writer has them, before it seals them as a chunk. The job goes on once a
//! [LOOKS_A_SECOND]th of a second of them came, not at each block a device delivers: each step seals what it writes.

use crate::jobs::Stop;
use core::task::{Context, Poll};
use eventfull_core::TrackKindOwned;
use std::sync::{Arc, Weak};
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::store::{ItemsWait, Look};
use sw_capture::eventfull_store::{Change, Count, Store, Subscription};
use ww_si::units::Sample;

/// How many times a second of samples a job reads on, at most, once it read all there was.
const LOOKS_A_SECOND: u64 = 10;

/// The growth of an input track.
pub(super) struct Growth {
    input: TrackRef,
    store: Weak<Store>,
    changes: Subscription,
    /// The samples of a series worth a step; 0 for an events track, whose items the store counts.
    worth: ww_si::Count<Sample, u64>,
    /// Whether a wait found that no more comes.
    ended: bool,
}

impl Growth {
    /// The growth of `input` in `store` from now on.
    pub(super) fn of(store: &Arc<Store>, input: TrackRef) -> Self {
        Self {
            input,
            store: Arc::downgrade(store),
            changes: store.subscribe(),
            worth: ww_si::Count::new(rate_of(store, input).unwrap_or(0) / LOOKS_A_SECOND),
            ended: false,
        }
    }

    /// Whether a wait found that the input's run ended.
    pub(super) fn ended(&self) -> bool {
        self.ended
    }

    /// Waits until the input holds more than the `held` items a step found, a series by as many as are worth one, its
    /// run ends, or one of `stops`, the job's and its results', is asked to stop or to look again.
    pub(super) async fn past(&mut self, held: u64, stops: &[Stop]) {
        core::future::poll_fn(|cx| self.poll(held, stops, cx)).await;
        self.changes.cancel_wait();
    }

    fn poll(&mut self, held: u64, stops: &[Stop], cx: &mut Context<'_>) -> Poll<()> {
        // each is polled, so that each wakes the task
        if stops.iter().fold(false, |asked, stop| stop.poll_asked(cx) || asked) {
            return Poll::Ready(());
        }
        let TrackRef { run, track } = self.input;
        match self.changes.poll_items(run, track, held.saturating_add(1), Count::Sealed, cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(ItemsWait::Reached(_)) => {}
            // the store counts no series' samples
            Poll::Ready(ItemsWait::NoSuchTrack) => return self.poll_samples(held, cx),
            Poll::Ready(_) => self.ended = true,
        }
        Poll::Ready(())
    }

    /// Ready once a series holds the samples worth a step past the `held` ones, or its run's writer changed.
    fn poll_samples(&mut self, held: u64, cx: &mut Context<'_>) -> Poll<()> {
        loop {
            // looked at after each change is taken: samples that come after the look change it again
            if self.poll_change(cx).is_pending() {
                return Poll::Pending;
            }
            if self.ended || self.samples().is_none_or(|end| end >= held.saturating_add(self.worth.get())) {
                return Poll::Ready(());
            }
        }
    }

    /// Where the samples of the input's series end, those not sealed yet included; `None` right after a seal and for a
    /// run no longer written: the step reads how far it goes.
    fn samples(&self) -> Option<u64> {
        let open = self.store.upgrade()?.open_series(self.input.run)?;
        open.get(&self.input.track).map(|open| open.samples().end)
    }

    /// Ready at a change of the input's track or of its run's writer.
    fn poll_change(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        loop {
            match self.changes.poll_changed(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Look::Changed(changes)) if !changes.iter().any(|change| self.concerns(change)) => {}
                Poll::Ready(Look::Changed(_)) => return Poll::Ready(()),
                Poll::Ready(Look::StoreGone) => {
                    self.ended = true;
                    return Poll::Ready(());
                }
            }
        }
    }

    /// Whether `change` is one of the input.
    fn concerns(&self, change: &Change) -> bool {
        match *change {
            Change::Run { run, .. } => run == self.input.run,
            Change::Track { run, track, .. } => TrackRef { run, track } == self.input,
            Change::Project { .. } => false,
        }
    }
}

/// The samples a second of series `input` in `store`, rounded down; `None` for a track that is no series.
fn rate_of(store: &Store, input: TrackRef) -> Option<u64> {
    let described = store.described(input.run).ok()?;
    let def = described.track_by_id(input.track)?;
    let TrackKindOwned::Series(series) = &def.kind else { return None };
    let clock = described.clocks.get(&def.clock.get())?;
    let (samples, seconds) = clock.ticks_per_second().checked_div(series.period)?.parts();
    samples.checked_div(seconds)
}
