//! The commands the panel sent and still waits on, polled once per frame without blocking: a call that is not
//! done asks for a repaint when it can go on.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

/// Most commands waiting at once; one more is refused and the panel says so.
pub(crate) const CALLS_MAX: usize = 16;

/// A command on its way, with what it gives once done.
type Waiting<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// [CALLS_MAX] commands are waiting already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Full;

/// The commands waiting for their answer.
pub(crate) struct Calls<T> {
    waiting: Vec<Waiting<T>>,
}

impl<T> Default for Calls<T> {
    fn default() -> Self {
        Self { waiting: Vec::new() }
    }
}

impl<T> Calls<T> {
    /// Sends `call`; it runs as [Self::poll] polls it.
    pub(crate) fn start(&mut self, call: impl Future<Output = T> + Send + 'static) -> Result<(), Full> {
        if self.waiting.len() >= CALLS_MAX {
            return Err(Full);
        }
        self.waiting.push(Box::pin(call));
        Ok(())
    }

    /// Runs every waiting command as far as it goes now and returns what the finished ones gave. One that waits
    /// asks `ctx` for a repaint when it can go on.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Vec<T> {
        if self.waiting.is_empty() {
            return Vec::new();
        }
        let waker = Waker::from(Arc::new(Repaint(ctx.clone())));
        let mut cx = Context::from_waker(&waker);
        let mut done = Vec::new();
        self.waiting.retain_mut(|call| match call.as_mut().poll(&mut cx) {
            Poll::Ready(value) => {
                done.push(value);
                false
            }
            Poll::Pending => true,
        });
        done
    }
}

/// Wakes the UI: the next frame polls the calls again.
pub(crate) struct Repaint(pub(crate) egui::Context);

impl Wake for Repaint {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.request_repaint();
    }
}
