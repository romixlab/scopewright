//! The pool of a page, which has one thread: the work runs on it in pieces, between which the page draws.

use crate::{Thread, Work};
use exact_units::Count;
use futures_channel::oneshot;
use std::io;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::MessageChannel;

/// The calling thread, under the calls of a pool of threads.
pub struct Pool(());

/// The turn of the one thread there is.
#[must_use = "the core goes back once this drops"]
pub struct Turn(());

impl Pool {
    /// A pool of the calling thread, whatever `_threads` asks for.
    pub fn new(_threads: Count<Thread, u32>) -> Self {
        Self(())
    }

    /// One.
    pub fn threads(&self) -> Count<Thread, u32> {
        Count::new(1)
    }

    /// Changes nothing: a page has one thread.
    pub fn set_threads(&self, _threads: Count<Thread, u32>) {}

    /// Runs `work` in turns with the page.
    ///
    /// # Errors
    ///
    /// Never.
    pub fn spawn(&self, work: Work) -> io::Result<()> {
        spawn_local(work);
        Ok(())
    }

    /// Runs `work` whole, in a turn of its own after the caller's.
    ///
    /// # Errors
    ///
    /// Never.
    pub fn run(&self, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        spawn_local(async move { work() });
        Ok(())
    }

    /// The thread is the caller's already.
    pub fn enter(&self) -> Turn {
        Turn(())
    }

    /// Does `work` on each of `parts`, one after the other.
    pub fn for_each<T: Send>(&self, parts: Vec<T>, work: impl Fn(T) + Sync) {
        parts.into_iter().for_each(work);
    }

    /// [Self::for_each], with what `init` makes once lent to each part.
    pub fn for_each_init<T: Send, S>(&self, parts: Vec<T>, init: impl Fn() -> S + Sync, work: impl Fn(&mut S, T) + Sync) {
        let mut kept = init();
        parts.into_iter().for_each(|part| work(&mut kept, part));
    }
}

/// Never: the page's thread has one priority.
pub fn is_computing() -> bool {
    false
}

/// Nothing: work that blocks cannot let the page go first.
pub fn give_way() {}

/// Goes on once the page drew and heard its messages.
pub async fn next_turn() {
    // what a page waits for stays on its thread, and the work that waits may not: it hears of it through a channel
    let (tell, told) = oneshot::channel();
    spawn_local(async move {
        next_message().await;
        tell.send(()).ok();
    });
    told.await.ok();
}

/// Waits until the page has handled the messages that came before now. No timer: those of a hidden tab are late by a second and
/// more.
pub async fn next_message() {
    let Ok(channel) = MessageChannel::new() else {
        // a browser without them still has timers
        return gloo_timers::future::TimeoutFuture::new(0).await;
    };
    let heard = js_sys::Promise::new(&mut |heard, _| channel.port1().set_onmessage(Some(&heard)));
    if channel.port2().post_message(&JsValue::NULL).is_ok() {
        JsFuture::from(heard).await.ok();
    } else {
        gloo_timers::future::TimeoutFuture::new(0).await;
    }
    channel.port1().close();
}
