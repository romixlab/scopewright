//! An analysis's input while it is still written, such as a recording: a job that read all of it waits here for more.

use crate::jobs::Stop;
use crate::work::Host;
use core::task::{Context, Poll};
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::store::{ItemsWait, Look};
use sw_capture::eventfull_store::{Change, Count, Store, Subscription};
use sw_capture::{Tick, TickSpan};

/// The growth of an input track.
pub(crate) struct Growth {
    input: TrackRef,
    /// Where the ticks the job reads end; `None` for one that reads all the input gets.
    until: Option<Tick>,
    changes: Subscription,
    /// Whether a wait found that no more comes.
    ended: bool,
}

impl Growth {
    /// The growth of `input` in `store` for a job that reads the ticks `read` of it; `None`, all of them.
    pub(crate) fn of(store: &Store, input: TrackRef, read: Option<TickSpan>) -> Self {
        Self {
            input,
            until: read.map(TickSpan::end),
            changes: store.subscribe(),
            ended: false,
        }
    }

    /// Whether more of what the job reads may come: `store` still writes the input's run, `session` still records it if
    /// it is a tape's, and not all of the job's span is sealed.
    pub(crate) fn goes_on<H: Host>(&self, session: &H, store: &Store) -> bool {
        let grows = !self.ended && store.is_written(self.input.run) && session.tapes().grows(self.input.run);
        grows && !self.until.is_some_and(|until| self.sealed_to(store, until))
    }

    /// Whether `store` holds the input sealed up to `until`; a run that does not read is not, and the job's step says why.
    fn sealed_to(&self, store: &Store, until: Tick) -> bool {
        let TrackRef { run, track } = self.input;
        let end = store.read_run(run).and_then(|held| held.chain_of(track).sealed_end(track));
        end.is_ok_and(|end| end.last_tick.is_some_and(|last| last >= until.0))
    }

    /// Waits until the input may hold more than `read` items sealed, its run ends, or the job is asked to `stop` or to look again.
    pub(crate) async fn past(&mut self, read: u64, stop: &Stop) {
        core::future::poll_fn(|cx| self.poll(read, stop, cx)).await;
        self.changes.cancel_wait();
    }

    fn poll(&mut self, read: u64, stop: &Stop, cx: &mut Context<'_>) -> Poll<()> {
        if stop.poll_asked(cx) {
            return Poll::Ready(());
        }
        let TrackRef { run, track } = self.input;
        match self.changes.poll_items(run, track, read.saturating_add(1), Count::Sealed, cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(ItemsWait::Reached(_)) => {}
            // the store counts no series' samples: any change of it may have sealed some
            Poll::Ready(ItemsWait::NoSuchTrack) => return self.poll_change(cx),
            Poll::Ready(_) => self.ended = true,
        }
        Poll::Ready(())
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
