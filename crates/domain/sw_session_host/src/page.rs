//! Long work on the one thread of a page, in turns with its window (PLAT-6).

use core::pin::pin;
use core::task::{Context, Poll, Waker};
use core::time::Duration;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::MessageChannel;

/// The time since a moment that does not change, for the turns of [spawn_turns].
pub fn since_start() -> impl Fn() -> Duration + Send + Sync + 'static {
    let began = web_time::Instant::now();
    move || began.elapsed()
}

/// Runs `work`, which is pending after each of its short turns and always goes on when it is polled.
///
/// The page draws and hears its messages between two of them. Such work must not be spawned as other work is: the page would poll it again at once.
pub fn spawn_turns(work: impl Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(async move {
        let mut work = pin!(work);
        let mut cx = Context::from_waker(Waker::noop());
        while work.as_mut().poll(&mut cx).is_pending() {
            next_message().await;
        }
    });
}

/// Waits until the page has handled the messages that came before now. No timer: those of a hidden tab are late by a second and
/// more.
async fn next_message() {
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
