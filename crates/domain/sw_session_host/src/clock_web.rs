//! The session clock on the browser's monotonic clock, `performance.now()`, for the web build (PLAT-6).

use crate::Clock;
use core::time::Duration;
use futures_lite::future::or;
use gloo_timers::future::TimeoutFuture;
use sw_api_types::SessionTime;
use sw_capture::Tick;
use web_time::{Instant, SystemTime, UNIX_EPOCH};
use wire_weaver::call::BoxFuture;
use ww_si::{Millis, Nanos};

/// The longest wait asked of the page at once, whose timer holds 31 bits; a longer sleep asks again.
const WAIT_MAX: Millis<u32> = Millis::new(3_600_000);

/// Session time on the page's clock, from the moment the clock was made.
///
/// A sleep ends on a whole millisecond, late rather than early. In a hidden tab the page's timers fire about once a
/// second, and later once a minute, so a sleep there ends that much late.
#[derive(Debug, Clone)]
pub struct SystemClock {
    zero: Instant,
    /// The browser's UTC as the clock was made.
    wall_zero: Tick,
}

impl SystemClock {
    /// A clock whose session time starts now.
    pub fn new() -> Self {
        // a browser whose clock stands before 1970 counts from there
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Self {
            zero: Instant::now(),
            wall_zero: Tick(i64::try_from(wall.as_nanos()).unwrap_or(i64::MAX)),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> SessionTime {
        let elapsed = i64::try_from(self.zero.elapsed().as_nanos()).map_or(Nanos::new(i64::MAX), Nanos::new);
        SessionTime::new(elapsed)
    }

    fn wall_zero(&self) -> Tick {
        self.wall_zero
    }

    /// Ready once `at` is reached. Dropped before, it takes the page's timer with it.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        let after = Duration::from_nanos(u64::try_from(at.raw()).unwrap_or(0));
        let deadline = self.zero.checked_add(after);
        Box::pin(async move {
            // past what the clock reaches: the wait outlasts the page
            let Some(deadline) = deadline else {
                return core::future::pending().await;
            };
            // the page's timer stays on the page's thread, the answer may cross to any
            let (mut over, ended) = futures_channel::oneshot::channel::<()>();
            wasm_bindgen_futures::spawn_local(async move {
                or(reached(deadline), over.cancellation()).await;
                // the sleep may be gone
                over.send(()).ok();
            });
            ended.await.ok();
        })
    }
}

/// Waits until `deadline` on the page's timers.
async fn reached(deadline: Instant) {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        let left = u32::try_from(left.as_nanos().div_ceil(1_000_000)).unwrap_or(u32::MAX);
        TimeoutFuture::new(left.min(WAIT_MAX.get())).await;
    }
}
