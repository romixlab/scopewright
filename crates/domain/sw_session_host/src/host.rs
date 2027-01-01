//! What the session needs of the process it runs in: a clock, and where its background work runs.

use sw_api_types::SessionTime;
use sw_capture::Tick;
use wire_weaver::call::{BoxFuture, Error};

/// The session's clock, given to `sw_commands::Commands` so tests run on a clock of their own.
pub trait Clock: Send + Sync {
    /// The session time now.
    fn now(&self) -> SessionTime;

    /// Where session time 0 is in UTC: nanoseconds since the Unix epoch. It anchors the session's clock in the
    /// project, so that a project opened again places the tapes of earlier sessions by when they were recorded.
    fn wall_zero(&self) -> Tick;

    /// A future that is ready once the session time reaches `at`.
    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()>;
}

/// Runs the session's background work, given to `sw_commands::Commands` so tests run it on a runtime of their own.
pub trait Tasks: Send + Sync {
    /// Runs `work`, called `name`, until it is done, off the caller's thread.
    ///
    /// # Errors
    ///
    /// When the work cannot be started, such as on a host out of threads.
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()>;

    /// Runs `work`, called `name`, where it may block on the disk: never on a thread that serves calls. A test host
    /// may run it at once, on the caller's thread. The commands wait for its answer.
    ///
    /// # Errors
    ///
    /// When the work cannot be started, such as on a host out of threads.
    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()>;

    /// Runs `work`, called `name`, as [Self::spawn] does, in turns with the other analyses on the compute pool (PLAT-88): for a
    /// job that computes, and between two pieces awaits [sw_compute::next_turn]. A host without a pool runs it as any other.
    ///
    /// # Errors
    ///
    /// When the work cannot be started, such as on a host out of threads.
    fn spawn_computing(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        self.spawn(name, work)
    }

    /// Runs `work`, called `name`, as [Self::blocking] does, on the compute pool (PLAT-88): for work that computes, and between
    /// two pieces calls [sw_compute::give_way]. A host without a pool runs it as any other.
    ///
    /// # Errors
    ///
    /// When the work cannot be started, such as on a host out of threads.
    fn computing(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        self.blocking(name, work)
    }
}

/// Runs `work` through `tasks`' [Tasks::blocking] and waits for its answer, so a command's disk work never blocks the
/// thread that serves calls.
///
/// # Errors
///
/// When the work cannot be started, or ends without an answer because it panicked.
pub async fn blocking<T: Send + 'static>(tasks: &dyn Tasks, name: &str, work: impl FnOnce() -> T + Send + 'static) -> Result<T, Error> {
    answer_of(name, work, |work| tasks.blocking(name, work)).await
}

/// Runs `work` through `tasks`' [Tasks::computing] and waits for its answer: a computation over a track, in turns with the
/// analyses (PLAT-88).
///
/// # Errors
///
/// When the work cannot be started, or ends without an answer because it panicked.
pub async fn computing<T: Send + 'static>(tasks: &dyn Tasks, name: &str, work: impl FnOnce() -> T + Send + 'static) -> Result<T, Error> {
    answer_of(name, work, |work| tasks.computing(name, work)).await
}

/// The answer of `work`, called `name`, which `start` starts.
async fn answer_of<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
    start: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
) -> Result<T, Error> {
    let (answer, answered) = futures_channel::oneshot::channel();
    let work = Box::new(move || {
        // A caller gone meanwhile wants no answer.
        answer.send(work()).ok();
    });
    start(work).map_err(|error| Error::unavailable(format!("{name} did not start: {error}")))?;
    answered.await.map_err(|gone| Error::internal(format!("{name} ended without an answer: {gone}")))
}
