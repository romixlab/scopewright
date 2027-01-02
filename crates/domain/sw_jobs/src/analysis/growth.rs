//! An analysis's input while it is still written, such as a recording: a job that read all of it waits here for more.
//!
//! A series' samples count as soon as its writer has them, before a chunk holds them: a job goes on at each block a
//! device delivers, and what came meanwhile is read in one step.

use crate::jobs::Stop;
use core::task::{Context, Poll};
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::store::{ItemsWait, Look};
use sw_capture::eventfull_store::{Change, Count, Store, Subscription};

/// The growth of an input track, and of those read beside it.
pub(super) struct Growth {
    input: TrackRef,
    /// The second tracks of operators of two (TL-283).
    beside: Vec<TrackRef>,
    changes: Subscription,
    /// Whether a wait found that no more comes.
    ended: bool,
}

impl Growth {
    /// The growth of `input` in `store` from now on.
    pub(super) fn of(store: &Store, input: TrackRef) -> Self {
        Self {
            input,
            beside: Vec::new(),
            changes: store.subscribe(),
            ended: false,
        }
    }

    /// The same, where the tracks `beside` the input are read too: more of one of them ends a wait as well.
    pub(super) fn with(self, beside: Vec<TrackRef>) -> Self {
        Self { beside, ..self }
    }

    /// Whether a wait found that the input's run ended.
    pub(super) fn ended(&self) -> bool {
        self.ended
    }

    /// Waits until the input may hold more than the `held` items a step found, its run ends, or one of `stops`, the
    /// job's and its results', is asked to stop or to look again.
    pub(super) async fn past(&mut self, held: u64, stops: &[Stop]) {
        core::future::poll_fn(|cx| self.poll(held, stops, cx)).await;
        self.changes.cancel_wait();
    }

    /// Whether the input's run ended; if not yet, `cx`'s task is woken at its next change. The changes up to now count as
    /// seen, so the caller reads the input after this.
    pub(super) fn poll_ended(&mut self, store: &Store, cx: &mut Context<'_>) -> bool {
        while let Poll::Ready(look) = self.changes.poll_changed(cx) {
            if matches!(look, Look::StoreGone) {
                self.ended = true;
                break;
            }
        }
        self.ended || !store.is_written(self.input.run)
    }

    /// Ends the wait of [Self::poll_ended].
    pub(super) fn rest(&mut self) {
        self.changes.cancel_wait();
    }

    fn poll(&mut self, held: u64, stops: &[Stop], cx: &mut Context<'_>) -> Poll<()> {
        // each is polled, so that each wakes the task
        if stops.iter().fold(false, |asked, stop| stop.poll_asked(cx) || asked) {
            return Poll::Ready(());
        }
        // the input may have ended, and the wait be for a track beside it
        if !self.beside.is_empty() {
            return self.poll_change(cx);
        }
        let TrackRef { run, track } = self.input;
        match self.changes.poll_items(run, track, held.saturating_add(1), Count::Sealed, cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(ItemsWait::Reached(_)) => {}
            // the store counts no series' samples: any change of it may have added some
            Poll::Ready(ItemsWait::NoSuchTrack) => return self.poll_change(cx),
            Poll::Ready(_) => self.ended = true,
        }
        Poll::Ready(())
    }

    /// Ready at a change of a track read or of its run's writer.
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

    /// Whether `change` is one of the input or of a track beside it.
    fn concerns(&self, change: &Change) -> bool {
        let mut read = core::iter::once(&self.input).chain(&self.beside);
        match *change {
            Change::Run { run, .. } | Change::Covered { run } => read.any(|track| track.run == run),
            Change::Track { run, track, .. } => read.any(|read| *read == TrackRef { run, track }),
            Change::Project { .. } => false,
        }
    }
}
