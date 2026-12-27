//! What stops and pauses a run.

use crate::lock::locked;
use crate::run::Time;
use atomic_waker::AtomicWaker;
use core::future::poll_fn;
use core::task::Poll;
use core::time::Duration;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use sw_api_types::SessionTime;

/// What holds a run.
#[derive(Debug, Default)]
struct Held {
    /// The person or an agent paused it.
    is_paused: bool,
    /// It stands ready and was not let go. Stays set when the run ends before that, so that the run is known as one that
    /// did nothing.
    waits_for_go: bool,
}

/// Stops and pauses a run, from any thread.
#[derive(Debug, Default)]
pub struct Control {
    stopped: AtomicBool,
    /// What runs the script died; counts no more once `ends` is set, as the app takes back what is left on then.
    lost: AtomicBool,
    held: Mutex<Held>,
    resumed: Condvar,
    /// When the time of an `on_end` is over; a stop no longer counts then.
    ends: Mutex<Option<SessionTime>>,
    waker: AtomicWaker,
}

impl Control {
    /// The control of a run that does nothing before [Self::go].
    pub(crate) fn ready() -> Self {
        let held = Held { is_paused: false, waits_for_go: true };
        Self { held: Mutex::new(held), ..Self::default() }
    }

    /// Lets a run that stands ready begin. False when it ended before, or was let go already.
    pub(crate) fn go(&self) -> bool {
        let mut held = locked(&self.held);
        let goes = held.waits_for_go && !self.is_done();
        if goes {
            held.waits_for_go = false;
        }
        drop(held);
        self.resumed.notify_all();
        goes
    }

    /// Whether the run was not let go: it stands ready, or ended before it began.
    pub(crate) fn waits_for_go(&self) -> bool {
        locked(&self.held).waits_for_go
    }

    /// Whether the run stands ready and can still be let go.
    pub(crate) fn is_ready(&self) -> bool {
        self.waits_for_go() && !self.is_done()
    }

    /// Waits on this thread until the run is let go or ends. Whether it was let go; true at once for one that never waits.
    pub(crate) fn wait_for_go(&self) -> bool {
        let held = locked(&self.held);
        let held = self.resumed.wait_while(held, |held| held.waits_for_go && !self.is_done());
        !held.unwrap_or_else(PoisonError::into_inner).waits_for_go
    }

    /// Ends the script at its next step; a wait ends at once.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.waker.wake();
        self.pause(false);
    }

    /// Ends a wait at once and holds the run no more: what runs the script died.
    pub(crate) fn lose(&self) {
        self.lost.store(true, Ordering::Release);
        self.waker.wake();
        self.pause(false);
    }

    /// Whether nothing goes on: the run was stopped, or what runs it died.
    fn is_done(&self) -> bool {
        self.is_stopped() || self.lost.load(Ordering::Acquire)
    }

    /// Holds the script at its next step, or lets it go on. A stopped one is not held, nor one whose `on_end` runs:
    /// its time would pass while it is held.
    pub fn pause(&self, paused: bool) {
        let mut held = locked(&self.held);
        // looked at under the lock, which `stop` and `ends_at` take after they noted theirs
        // spirit-level: allow(nested-locks) nothing that holds `ends` waits for `held`
        held.is_paused = paused && !self.is_done() && locked(&self.ends).is_none();
        drop(held);
        self.resumed.notify_all();
    }

    /// Whether the run was stopped.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(crate) fn is_paused(&self) -> bool {
        locked(&self.held).is_paused
    }

    /// Waits on this thread while the run is paused.
    pub(crate) fn hold(&self) {
        let held = locked(&self.held);
        let held = self.resumed.wait_while(held, |held| held.is_paused && !self.is_done());
        drop(held.unwrap_or_else(PoisonError::into_inner));
    }

    /// Waits on this thread while the run is paused, `max` at the longest. Whether the run goes on.
    pub(crate) fn hold_for(&self, max: Duration) -> bool {
        let held = locked(&self.held);
        let held = self.resumed.wait_timeout_while(held, max, |held| held.is_paused && !self.is_done());
        let (held, waited) = held.unwrap_or_else(PoisonError::into_inner);
        drop(held);
        !waited.timed_out()
    }

    /// Whether the script is to end now.
    pub(crate) fn is_over(&self, time: &dyn Time) -> bool {
        match *locked(&self.ends) {
            Some(end) => time.now().raw() >= end.raw(),
            None => self.is_done(),
        }
    }

    /// Gives an `on_end` until `end`, also after a stop, and lets a held script go on. Only the first end counts:
    /// nothing the script does gives it more time.
    pub(crate) fn ends_at(&self, end: SessionTime) {
        locked(&self.ends).get_or_insert(end);
        self.pause(false);
    }

    /// Gives the app until `end` to put the values back, after the script ended.
    pub(crate) fn puts_back_until(&self, end: SessionTime) {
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
            if self.is_done() { Poll::Ready(()) } else { Poll::Pending }
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::{block_on, poll_once};
    use wire_weaver::call::BoxFuture;
    use ww_si::Nanos;

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    /// A time that stands still, and passes only what is over already.
    struct Still(i64);

    impl Time for Still {
        fn now(&self) -> SessionTime {
            at(self.0)
        }

        fn sleep_until(&self, until: SessionTime) -> BoxFuture<'static, ()> {
            let is_over = until.raw() <= self.0;
            Box::pin(poll_fn(move |_| if is_over { Poll::Ready(()) } else { Poll::Pending }))
        }
    }

    #[test]
    fn a_stop_wakes_a_wait_and_a_held_script() {
        let control = Control::default();
        control.pause(true);
        assert!(control.is_paused(), "it is held");
        assert!(block_on(poll_once(control.over(&Still(0)))).is_none(), "nothing ends it yet");
        control.stop();
        assert!(!control.is_paused(), "a stop lets it go on to its end");
        assert!(block_on(poll_once(control.over(&Still(0)))).is_some(), "the wait ends");
        control.hold();
    }

    #[test]
    fn a_run_that_stands_ready_waits_for_its_go_alone() {
        let control = Control::ready();
        control.pause(true);
        control.pause(false);
        assert!(control.is_ready(), "a pause and its end let nothing go");
        assert!(control.go(), "it is let go");
        assert!(control.wait_for_go(), "it goes on at once");
        assert!(!control.go(), "it is let go once");
        assert!(Control::default().wait_for_go(), "any other run waits for no go");
    }

    #[test]
    fn a_run_stopped_before_its_go_never_goes() {
        let control = Control::ready();
        control.stop();
        assert!(!control.wait_for_go(), "the wait ends without a go");
        assert!(!control.go(), "a go comes too late");
        assert!(control.waits_for_go(), "it is known as one that did nothing");
        assert!(!control.is_ready(), "and nothing can let it go");
    }

    #[test]
    fn the_time_of_an_end_is_given_once() {
        let control = Control::default();
        control.stop();
        control.ends_at(at(5));
        assert!(!control.is_over(&Still(4)), "its cleanup runs after the stop");
        control.ends_at(at(50));
        control.stop();
        assert!(control.is_over(&Still(5)), "a second end or a second stop gives no more time");
    }

    #[test]
    fn a_cleanup_is_not_held() {
        let control = Control::default();
        control.pause(true);
        control.ends_at(at(5));
        assert!(!control.is_paused(), "the held script goes on to its cleanup");
        control.pause(true);
        assert!(!control.is_paused(), "a pause does not hold it");
        control.hold();
    }
}
