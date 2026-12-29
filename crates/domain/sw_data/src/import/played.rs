//! A stand-in for the worker's process: a player on a thread, over pipes.

use super::error::ImportError;
use core::task::{Context, Poll, Waker};
use core::time::Duration;
use std::io::{PipeReader, PipeWriter, pipe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use ww_si::Millis;

/// Plays the process of an import on a thread: it hears the app on the first pipe and answers on the second.
pub(crate) type Player = Arc<dyn Fn(PipeReader, PipeWriter) + Send + Sync>;

/// A player on its thread. A thread cannot be killed: one that is counts as gone, and sees its pipes close.
#[derive(Clone, Default)]
pub(crate) struct Played(Arc<(Mutex<State>, Condvar)>);

#[derive(Default)]
struct State {
    is_over: bool,
    waker: Option<Waker>,
}

/// Tells the end of the thread, also of one that panics.
struct Leaves(Played);

impl Drop for Leaves {
    fn drop(&mut self) {
        self.0.kill();
    }
}

impl Played {
    /// `player` at work, with the app's ends of its pipes: where it answers, and where it listens.
    ///
    /// # Errors
    ///
    /// [ImportError::Start] when the system gives no pipe.
    pub(crate) fn start(player: &Player) -> Result<(Self, PipeReader, PipeWriter), ImportError> {
        let (hears, to) = pipe().map_err(ImportError::Start)?;
        let (from, says) = pipe().map_err(ImportError::Start)?;
        let (player, played) = (Arc::clone(player), Self::default());
        let leaves = Leaves(played.clone());
        std::thread::spawn(move || {
            let _leaves = leaves;
            player(hears, says);
        });
        Ok((played, from, to))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn kill(&self) {
        let waker = {
            let mut state = self.state();
            state.is_over = true;
            state.waker.take()
        };
        self.0.1.notify_all();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub(crate) fn poll_ended(&self, cx: &mut Context<'_>) -> Poll<String> {
        let mut state = self.state();
        if state.is_over {
            return Poll::Ready("it ended".to_owned());
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }

    pub(crate) fn wait_end(&self, max: Millis<u32>) -> Option<String> {
        let waited = self.0.1.wait_timeout_while(self.state(), Duration::from(max), |state| !state.is_over);
        let is_over = waited.unwrap_or_else(PoisonError::into_inner).0.is_over;
        is_over.then(|| "it ended".to_owned())
    }
}
