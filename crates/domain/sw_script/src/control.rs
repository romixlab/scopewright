//! What stops and pauses a run.

use crate::lock::locked;
use crate::run::Time;
use atomic_waker::AtomicWaker;
use core::future::poll_fn;
use core::task::Poll;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use sw_api_types::SessionTime;

/// Stops and pauses a run, from any thread.
#[derive(Debug, Default)]
pub struct Control {
    stopped: AtomicBool,
    paused: Mutex<bool>,
    resumed: Condvar,
    /// When the time of an `on_end` is over; a stop no longer counts then.
    ends: Mutex<Option<SessionTime>>,
    waker: AtomicWaker,
}

impl Control {
    /// Ends the script at its next step; a wait ends at once.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.waker.wake();
        self.pause(false);
    }

    /// Holds the script at its next step, or lets it go on. A stopped one is not held.
    pub fn pause(&self, paused: bool) {
        let paused = paused && !self.is_stopped();
        *locked(&self.paused) = paused;
        self.resumed.notify_all();
    }

    /// Whether the run was stopped.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(crate) fn is_paused(&self) -> bool {
        *locked(&self.paused)
    }

    /// Waits on this thread while the run is paused.
    pub(crate) fn hold(&self) {
        let paused = locked(&self.paused);
        let held = self.resumed.wait_while(paused, |paused| *paused && !self.is_stopped());
        drop(held.unwrap_or_else(PoisonError::into_inner));
    }

    /// Whether the script is to end now.
    pub(crate) fn is_over(&self, time: &dyn Time) -> bool {
        match *locked(&self.ends) {
            Some(end) => time.now().raw() >= end.raw(),
            None => self.is_stopped(),
        }
    }

    /// Gives an `on_end` until `end`, also after a stop, and lets a held script go on.
    pub(crate) fn ends_at(&self, end: SessionTime) {
        *locked(&self.ends) = Some(end);
        self.pause(false);
    }

    /// Ready once the script is to end.
    pub(crate) async fn over(&self, time: &dyn Time) {
        let end = *locked(&self.ends);
        if let Some(end) = end {
            return time.sleep_until(end).await;
        }
        poll_fn(|cx| {
            self.waker.register(cx.waker());
            if self.is_stopped() { Poll::Ready(()) } else { Poll::Pending }
        })
        .await;
    }
}
