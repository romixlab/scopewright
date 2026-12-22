//! The session clock on the host's monotonic clock, for the app and the headless host.

use crate::Clock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sw_api_types::SessionTime;
use sw_capture::Tick;
use wire_weaver::call::BoxFuture;
use ww_si::Nanos;

/// Session time on [Instant], from the moment the clock was made.
///
/// A sleep runs on a thread of its own. Sleeps are held approvals, a few per actor at most
/// ([sw_api_types::APPROVALS_OPEN_MAX]), one per reader of the changes while appends fold, one per split of a recording that runs, and one per reader of live tracks between two looks
/// ([sw_capture_api::LIVE_EVERY_MAX] at most), so the threads stay few.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    zero: Instant,
    /// The system's UTC as the clock was made.
    wall_zero: Tick,
}

impl SystemClock {
    /// A clock whose session time starts now.
    pub fn new() -> Self {
        Self { zero: Instant::now(), wall_zero: system_wall() }
    }
}

/// The system's UTC now: nanoseconds since the Unix epoch, negative before it; past what i64 holds, its bound.
fn system_wall() -> Tick {
    let nanos = |since: Duration| i64::try_from(since.as_nanos()).unwrap_or(i64::MAX);
    Tick(match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(since) => nanos(since),
        Err(before) => -nanos(before.duration()),
    })
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> SessionTime {
        // A session would have to run for 292 years to pass i64 nanoseconds.
        let elapsed = i64::try_from(self.zero.elapsed().as_nanos()).map_or(Nanos::new(i64::MAX), Nanos::new);
        SessionTime::new(elapsed)
    }

    fn wall_zero(&self) -> Tick {
        self.wall_zero
    }

    /// Ready once `at` is reached. When no thread can be started it is ready at once, so a held call times out
    /// and is refused rather than waiting without end.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        let after = Duration::from_nanos(u64::try_from(at.raw()).unwrap_or(0));
        let deadline = self.zero.checked_add(after);
        let (sender, receiver) = futures_channel::oneshot::channel::<()>();
        let started = std::thread::Builder::new().name("sw-session-sleep".to_owned()).spawn(move || {
            // Past what Instant reaches, the wait outlasts the process.
            std::thread::sleep(deadline.map_or(Duration::MAX, |d| d.saturating_duration_since(Instant::now())));
            // The receiver is gone when the call ended first; nothing waits for this sleep then.
            sender.send(()).ok();
        });
        Box::pin(async move {
            if started.is_ok() {
                receiver.await.ok();
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_time_starts_at_zero_and_moves_on() {
        let clock = SystemClock::new();
        let first = clock.now();
        assert!(first.raw() >= 0, "{first:?}");
        assert!(clock.now() >= first, "monotonic");
    }

    #[test]
    fn a_sleep_ends_once_its_time_is_reached() {
        let clock = SystemClock::new();
        let at = SessionTime::new(Nanos::new(clock.now().raw() + 1_000_000));
        futures_lite::future::block_on(clock.sleep_until(at));
        assert!(clock.now() >= at, "woke at {:?}, before {at:?}", clock.now());
    }

    #[test]
    fn a_sleep_until_a_past_time_ends_at_once() {
        let clock = SystemClock::new();
        futures_lite::future::block_on(clock.sleep_until(SessionTime::new(Nanos::new(0))));
    }
}
