//! What the session needs of the process it runs in: a clock, and where its background work runs.

use sw_api_types::SessionTime;
use wire_weaver::call::BoxFuture;

/// The session's clock, given to [Commands](crate::Commands) so tests run on a clock of their own.
pub trait Clock: Send + Sync {
    /// The session time now.
    fn now(&self) -> SessionTime;

    /// A future that is ready once the session time reaches `at`.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()>;
}

/// Runs the session's background work, given to [Commands](crate::Commands) so tests run it on a runtime of their own.
pub trait Tasks: Send + Sync {
    /// Runs `work`, called `name`, until it is done, off the caller's thread.
    ///
    /// # Errors
    ///
    /// When the work cannot be started, such as on a host out of threads.
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()>;
}
