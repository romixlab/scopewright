//! The time links are counted with.

use core::time::Duration;
use std::time::UNIX_EPOCH;
use ww_iroh::{Clock, Sleep, SystemClock};

/// The time a link's life is counted with; a test gives one it moves by hand.
pub trait Time: Clock {
    /// The time since 1970 by the PC's clock. A person may set it back or forth, and it goes on while the PC sleeps.
    fn wall(&self) -> Duration;
}

/// A link's time as `ww_iroh` takes it, so that one time moves all limits of a link.
#[derive(Debug, Clone)]
pub(crate) struct Shared(pub(crate) std::sync::Arc<dyn Time>);

impl Clock for Shared {
    fn now(&self) -> Duration {
        self.0.now()
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        self.0.sleep(duration)
    }
}

/// The system's time.
#[derive(Debug, Clone, Copy)]
pub struct SystemTime(SystemClock);

impl SystemTime {
    /// A time that counts from now.
    #[must_use]
    pub fn new() -> Self {
        Self(SystemClock::new())
    }
}

impl Default for SystemTime {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemTime {
    fn now(&self) -> Duration {
        self.0.now()
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        self.0.sleep(duration)
    }
}

impl Time for SystemTime {
    fn wall(&self) -> Duration {
        std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
    }
}

/// When a link ends, by both clocks: the one that never goes back stands still while some PCs sleep, and the other one may be
/// set back. The earlier of the two ends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct End {
    /// By [Clock::now].
    pub(crate) now: Duration,
    /// By [Time::wall].
    pub(crate) wall: Duration,
}

impl End {
    /// The end `left` from now.
    pub(crate) fn after(time: &dyn Time, left: Duration) -> Self {
        Self {
            now: time.now().saturating_add(left),
            wall: time.wall().saturating_add(left),
        }
    }

    /// The end at `wall`, for a link kept from an earlier run: never later than `life` from now, whatever the PC's clock says.
    pub(crate) fn at(time: &dyn Time, wall: Duration, life: Duration) -> Self {
        let left = wall.saturating_sub(time.wall()).min(life);
        Self { now: time.now().saturating_add(left), wall }
    }

    /// The time left; zero once it ended.
    pub(crate) fn left(&self, time: &dyn Time) -> Duration {
        self.now.saturating_sub(time.now()).min(self.wall.saturating_sub(time.wall()))
    }
}

/// A time moved by hand.
#[cfg(feature = "test-support")]
pub(crate) mod testing {
    use super::Time;
    use core::time::Duration;
    use std::sync::Arc;
    use tokio::sync::watch;
    use ww_iroh::{Clock, Sleep};

    /// A time that stands still until the test moves it.
    #[derive(Debug, Clone)]
    pub struct ManualTime(Arc<watch::Sender<(Duration, Duration)>>);

    impl Default for ManualTime {
        fn default() -> Self {
            Self(Arc::new(watch::Sender::new((Duration::ZERO, Duration::from_secs(1_800_000_000)))))
        }
    }

    impl ManualTime {
        /// Lets `by` pass.
        pub fn advance(&self, by: Duration) {
            self.0.send_modify(|(now, wall)| {
                *now += by;
                *wall += by;
            });
        }

        /// Lets the PC sleep for `by`: only the wall clock goes on.
        pub fn sleep_through(&self, by: Duration) {
            self.0.send_modify(|(_, wall)| *wall += by);
        }

        /// Sets the wall clock back by `by`.
        pub fn set_back(&self, by: Duration) {
            self.0.send_modify(|(_, wall)| *wall -= by);
        }
    }

    impl Clock for ManualTime {
        fn now(&self) -> Duration {
            self.0.borrow().0
        }

        fn sleep(&self, duration: Duration) -> Sleep {
            let at = self.now() + duration;
            let mut moved = self.0.subscribe();
            Box::pin(async move {
                // the sender gone: the test is over
                moved.wait_for(|(now, _)| *now >= at).await.map(drop).ok();
            })
        }
    }

    impl Time for ManualTime {
        fn wall(&self) -> Duration {
            self.0.borrow().1
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::testing::ManualTime;
    use super::{End, Time as _};
    use core::time::Duration;

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn a_sleep_of_the_pc_and_a_clock_set_back_do_not_lengthen_a_link() {
        let time = ManualTime::default();
        let end = End::after(&time, 4 * HOUR);
        time.sleep_through(3 * HOUR);
        assert_eq!(end.left(&time), HOUR, "the PC slept 3 h of it");
        time.set_back(3 * HOUR);
        time.advance(4 * HOUR);
        assert_eq!(end.left(&time), Duration::ZERO, "4 h passed, whatever the clock on the wall says");
    }

    #[test]
    fn a_kept_link_ends_at_its_time_and_never_later_than_its_life() {
        let time = ManualTime::default();
        let wall = time.wall() + HOUR;
        assert_eq!(End::at(&time, wall, 4 * HOUR).left(&time), HOUR);
        time.set_back(100 * HOUR);
        assert_eq!(End::at(&time, wall, 4 * HOUR).left(&time), 4 * HOUR);
    }
}
