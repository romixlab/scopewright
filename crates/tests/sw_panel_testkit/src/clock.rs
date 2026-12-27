//! A session clock that stands still between two moves.

use std::sync::atomic::{AtomicI64, Ordering};
use sw_api::sw_api_types::SessionTime;
use sw_commands::Tick;
use sw_session_host::Clock;
use wire_weaver::call::BoxFuture;
use ww_si::{Millis, Nanos};

/// A session clock that moves only when a test moves it: what a small lane shows is then the same in each run.
#[derive(Debug)]
pub struct HeldClock(AtomicI64);

impl HeldClock {
    /// A clock that stands at `start`.
    #[must_use]
    pub fn at(start: Nanos<i64>) -> Self {
        Self(AtomicI64::new(start.get()))
    }

    /// Moves it on by `by`.
    pub fn advance(&self, by: Millis<u32>) {
        self.0.fetch_add(i64::from(by.get()) * 1_000_000, Ordering::SeqCst);
    }
}

impl Clock for HeldClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(self.0.load(Ordering::SeqCst)))
    }

    fn wall_zero(&self) -> Tick {
        Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(core::future::pending())
    }
}
