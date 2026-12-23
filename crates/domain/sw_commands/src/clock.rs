//! The session clock on the host's monotonic clock, for the app and the headless host.

use crate::Clock;
use crate::lock::locked;
use core::pin::Pin;
use core::task::{Context, Poll, Waker};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sw_api_types::SessionTime;
use sw_capture::Tick;
use wire_weaver::call::BoxFuture;
use ww_si::Nanos;

/// Session time on [Instant], from the moment the clock was made.
///
/// All its sleeps, and those of its clones, wait on one thread. It starts with the first of them and ends with the
/// clock and the last sleep.
#[derive(Debug, Clone)]
pub struct SystemClock {
    zero: Instant,
    /// The system's UTC as the clock was made.
    wall_zero: Tick,
    timer: Arc<Timer>,
}

impl SystemClock {
    /// A clock whose session time starts now.
    pub fn new() -> Self {
        Self {
            zero: Instant::now(),
            wall_zero: system_wall(),
            timer: Arc::default(),
        }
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
    /// and is refused rather than waiting without end. Dropped before, it leaves nothing behind.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        let after = Duration::from_nanos(u64::try_from(at.raw()).unwrap_or(0));
        Box::pin(Sleep {
            timer: self.timer.clone(),
            deadline: self.zero.checked_add(after),
            id: None,
        })
    }
}

/// A sleep on the thread of `timer`.
struct Sleep {
    timer: Arc<Timer>,
    /// `None` past what Instant reaches: the wait outlasts the process.
    deadline: Option<Instant>,
    /// Its number among the sleeps that wait, from its first look on.
    id: Option<u64>,
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let Some(deadline) = self.deadline else { return Poll::Pending };
        if deadline <= Instant::now() {
            return Poll::Ready(());
        }
        match self.timer.wait(deadline, self.id, cx.waker()) {
            Ok(id) => {
                self.id = Some(id);
                Poll::Pending
            }
            // no thread to wait on
            Err(_) => Poll::Ready(()),
        }
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        if let (Some(deadline), Some(id)) = (self.deadline, self.id) {
            // its waker may hold the last of a task with sleeps of its own, so it goes once the lock is free
            let removed = locked(&self.timer.shared.state).waiting.remove(&(deadline, id));
            drop(removed);
        }
    }
}

/// The thread that wakes the sleeps of a clock; it ends when this is dropped.
#[derive(Debug, Default)]
struct Timer {
    shared: Arc<Shared>,
}

/// What the sleeps and the thread share.
#[derive(Debug, Default)]
struct Shared {
    state: Mutex<Waiting>,
    /// Told when the thread has to look at the state again.
    changed: Condvar,
}

/// The sleeps that wait.
#[derive(Debug, Default)]
struct Waiting {
    /// What to wake at each deadline, told apart by the sleep's number.
    waiting: BTreeMap<(Instant, u64), Waker>,
    /// The number of the next sleep.
    next: u64,
    /// The thread runs.
    started: bool,
    /// The clock and its sleeps are gone.
    ended: bool,
}

impl Timer {
    /// Wakes `waker` at `deadline`, for the sleep `id` when it waits already. Gives the sleep's number.
    ///
    /// # Errors
    ///
    /// When the thread cannot be started.
    fn wait(&self, deadline: Instant, id: Option<u64>, waker: &Waker) -> std::io::Result<u64> {
        let mut state = locked(&self.shared.state);
        if !state.started {
            let shared = self.shared.clone();
            // spirit-level: allow(lock-held-across) once in a clock's life; without the lock two sleeps start two threads
            std::thread::Builder::new().name("sw-timer".to_owned()).spawn(move || shared.run())?;
            state.started = true;
        }
        let id = id.unwrap_or_else(|| {
            state.next += 1;
            state.next
        });
        let replaced = state.waiting.insert((deadline, id), waker.clone());
        let is_first = state.waiting.first_key_value().is_some_and(|(first, _)| *first == (deadline, id));
        drop(state);
        drop(replaced);
        if is_first {
            self.shared.changed.notify_one();
        }
        Ok(id)
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        locked(&self.shared.state).ended = true;
        self.shared.changed.notify_one();
    }
}

impl Shared {
    /// Wakes each sleep at its deadline until the clock ends.
    fn run(&self) {
        while let Some(due) = self.next_due() {
            due.into_iter().for_each(Waker::wake);
        }
    }

    /// Waits for the next deadline and takes the sleeps that reached it; `None` when the clock ended.
    fn next_due(&self) -> Option<Vec<Waker>> {
        const POISONED: &str = "a panic while the state was held poisoned it";
        let mut state = locked(&self.state);
        loop {
            if state.ended {
                return None;
            }
            let now = Instant::now();
            let first = state.waiting.first_key_value().map(|((deadline, _), _)| *deadline);
            state = match first {
                Some(deadline) if deadline <= now => {
                    let later = state.waiting.split_off(&(now, u64::MAX));
                    return Some(core::mem::replace(&mut state.waiting, later).into_values().collect());
                }
                Some(deadline) => self.changed.wait_timeout(state, deadline.duration_since(now)).expect(POISONED).0,
                None => self.changed.wait(state).expect(POISONED),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::mpsc;
    use std::task::Wake;
    use std::thread::ThreadId;

    /// Sends the thread it is woken on.
    struct Told(mpsc::Sender<ThreadId>);

    impl Wake for Told {
        fn wake(self: Arc<Self>) {
            self.0.send(std::thread::current().id()).expect("the test listens");
        }
    }

    /// The time `after` from now on `clock`.
    fn from_now(clock: &SystemClock, after: Nanos<i64>) -> SessionTime {
        SessionTime::new(Nanos::new(clock.now().raw() + after.get()))
    }

    fn waiting(clock: &SystemClock) -> usize {
        locked(&clock.timer.shared.state).waiting.len()
    }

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

    #[test]
    fn a_thousand_sleeps_share_one_thread() {
        let clock = SystemClock::new();
        let (send, woken) = mpsc::channel();
        let waker = Waker::from(Arc::new(Told(send)));
        let mut cx = Context::from_waker(&waker);
        let at = from_now(&clock, Nanos::new(200_000_000));
        let mut sleeps: Vec<_> = (0..1000).map(|_| clock.sleep_until(at)).collect();
        let held = sleeps
            .iter_mut()
            .filter_map(|sleep| sleep.as_mut().poll(&mut cx).is_pending().then_some(()))
            .count();
        let threads: HashSet<_> = woken.iter().take(held).collect();
        assert!(threads.len() <= 1, "{held} sleeps were woken on {} threads", threads.len());
        assert!(clock.now() >= at, "none is woken early");
        assert!(sleeps.iter_mut().all(|sleep| sleep.as_mut().poll(&mut cx).is_ready()), "each is over");
        assert_eq!(waiting(&clock), 0, "nothing waits any more");
    }

    #[test]
    fn a_dropped_sleep_leaves_nothing_behind() {
        let clock = SystemClock::new();
        let mut cx = Context::from_waker(Waker::noop());
        let hour = from_now(&clock, Nanos::new(3_600_000_000_000));
        let mut sleeps: Vec<_> = (0..1000).map(|_| clock.sleep_until(hour)).collect();
        for _ in 0..2 {
            assert!(sleeps.iter_mut().all(|sleep| sleep.as_mut().poll(&mut cx).is_pending()), "an hour is not over");
            assert_eq!(waiting(&clock), 1000, "each waits once, however often it is looked at");
        }
        drop(sleeps);
        assert_eq!(waiting(&clock), 0);
    }

    #[test]
    fn an_earlier_sleep_ends_before_a_later_one_that_waits() {
        let clock = SystemClock::new();
        let mut later = clock.sleep_until(from_now(&clock, Nanos::new(3_600_000_000_000)));
        assert!(later.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
        futures_lite::future::block_on(clock.sleep_until(from_now(&clock, Nanos::new(1_000_000))));
    }

    #[test]
    fn the_thread_ends_with_the_clock() {
        let clock = SystemClock::new();
        let shared = clock.timer.shared.clone();
        futures_lite::future::block_on(clock.sleep_until(from_now(&clock, Nanos::new(1_000_000))));
        drop(clock);
        while Arc::strong_count(&shared) > 1 {
            std::thread::yield_now();
        }
    }
}
