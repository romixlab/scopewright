//! Wakes the one task that looks after a session: something changed, or the session ended.

use crate::lock::locked;
use core::future::poll_fn;
use core::task::{Context, Poll, Waker};
use std::sync::Mutex;

/// Wakes the task that waits on it. Several nudges before its next wait are one.
#[derive(Debug, Default)]
pub struct Nudge {
    state: Mutex<Nudged>,
}

#[derive(Debug, Default)]
struct Nudged {
    nudged: bool,
    waker: Option<Waker>,
}

impl Nudge {
    /// Wakes the task, or tells it at its next wait.
    pub fn nudge(&self) {
        let waker = {
            let mut state = locked(&self.state);
            state.nudged = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Ready once nudged since the last time it was.
    pub fn poll(&self, cx: &Context<'_>) -> Poll<()> {
        let mut state = locked(&self.state);
        if core::mem::take(&mut state.nudged) {
            return Poll::Ready(());
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }

    /// Waits for the next nudge.
    pub fn nudged(&self) -> impl Future<Output = ()> + Send + '_ {
        poll_fn(|cx| self.poll(cx))
    }
}
