//! The session's runtime (PLAT-53): tokio workers named `sw-session` serve the window's calls, so no call runs on the
//! GUI thread, and tokio's blocking pool runs the commands' disk work.

use std::num::NonZeroUsize;
use std::sync::Arc;
use sw_session_host::{Tasks, Threads};
use wire_weaver::call::BoxFuture;

/// The name of the runtime's worker threads.
pub const THREAD_NAME: &str = "sw-session";

/// A tokio runtime with `session.threads` workers and the blocking pool, alive as long as the session.
pub struct SessionRuntime {
    runtime: tokio::runtime::Runtime,
}

impl SessionRuntime {
    /// Starts the runtime with `threads` workers.
    ///
    /// # Errors
    ///
    /// When the system starts no threads for it.
    pub fn start(threads: NonZeroUsize) -> std::io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(threads.get())
            .thread_name(THREAD_NAME)
            .enable_time()
            .build()?;
        Ok(Self { runtime })
    }

    /// Where work is handed to the runtime.
    pub fn handle(&self) -> &tokio::runtime::Handle {
        self.runtime.handle()
    }

    /// The session's background work: the long jobs on threads of their own, the disk work on the blocking pool,
    /// what computes on the compute pool.
    pub fn tasks(&self) -> Arc<dyn Tasks> {
        Arc::new(SessionTasks { handle: self.handle().clone() })
    }
}

/// [Tasks] on the session runtime.
struct SessionTasks {
    handle: tokio::runtime::Handle,
}

impl Tasks for SessionTasks {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        // A recording or a follower runs for long and may block between its awaits: a worker would starve.
        Threads.spawn(name, work)
    }

    fn blocking(&self, _name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        // The task ends by itself and answers through `work`, so nothing joins it.
        if sw_compute::is_computing() {
            // The runtime may start a thread for it, which takes the priority of the thread that asks and later saves a
            // recording: a worker asks, whose priority is normal (PLAT-88).
            drop(self.handle.spawn(async move { drop(tokio::task::spawn_blocking(work)) }));
        } else {
            drop(self.handle.spawn_blocking(work));
        }
        Ok(())
    }

    fn spawn_computing(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        Threads.spawn_computing(name, work)
    }

    fn computing(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        Threads.computing(name, work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_work_runs_on_the_blocking_pool_not_the_callers_thread() {
        let runtime = SessionRuntime::start(NonZeroUsize::MIN).expect("the runtime starts");
        let caller = std::thread::current().id();
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let work = Box::new(move || sender.send(std::thread::current().id()).expect("the test waits"));
        runtime.tasks().blocking("sw-test", work).expect("the work starts");
        let ran_on = receiver.recv().expect("the work ran");
        assert_ne!(ran_on, caller, "the caller never blocks on the disk");
    }
}
