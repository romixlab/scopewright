//! Long work on the one thread of a page, in turns with its window (PLAT-6).

use core::pin::pin;
use core::task::{Context, Waker};
use core::time::Duration;
use sw_compute::next_message;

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
