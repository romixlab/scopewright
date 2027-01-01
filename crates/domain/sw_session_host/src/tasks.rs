//! The session's background work on threads of its own, for the app and the headless host; in a browser on the page's
//! event loop.

use crate::Tasks;
use wire_weaver::call::BoxFuture;

/// Runs each piece of work on a thread named after it, until the work is done.
///
/// The work is a running recording, one at a time, so the threads stay few. A page has no threads: there the work
/// takes turns with the window on the page's event loop, and blocking work, which touches no disk there, runs whole in
/// a turn of its own after the caller's. Work that computes runs on the compute pool of the process instead (PLAT-88).
#[derive(Debug, Default, Clone, Copy)]
pub struct Threads;

#[cfg(not(target_arch = "wasm32"))]
impl Tasks for Threads {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        // The work ends by itself, so nothing joins the thread.
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || futures_lite::future::block_on(work))
            .map(drop)
    }

    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        std::thread::Builder::new().name(name.to_owned()).spawn(work).map(drop)
    }

    fn spawn_computing(&self, _name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        sw_compute::shared().spawn(work)
    }

    fn computing(&self, _name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        sw_compute::shared().run(work)
    }
}

#[cfg(target_arch = "wasm32")]
impl Tasks for Threads {
    fn spawn(&self, _name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        wasm_bindgen_futures::spawn_local(work);
        Ok(())
    }

    fn blocking(&self, _name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        wasm_bindgen_futures::spawn_local(async move { work() });
        Ok(())
    }

    fn spawn_computing(&self, _name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        sw_compute::shared().spawn(work)
    }

    fn computing(&self, _name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        sw_compute::shared().run(work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_runs_on_a_thread_of_its_name() {
        let (sender, receiver) = futures_channel::oneshot::channel();
        let work = Box::pin(async move {
            let name = std::thread::current().name().map(str::to_owned);
            sender.send(name).expect("the test waits");
        });
        Threads.spawn("sw-test", work).expect("a thread starts");
        let name = futures_lite::future::block_on(receiver).expect("the work ran");
        assert_eq!(name.as_deref(), Some("sw-test"), "a debugger tells what the thread does");
    }

    #[test]
    fn blocking_work_answers_from_a_thread_of_its_name() {
        let work = || std::thread::current().name().map(str::to_owned);
        let name = futures_lite::future::block_on(crate::host::blocking(&Threads, "sw-disk", work)).expect("the work ran");
        assert_eq!(name.as_deref(), Some("sw-disk"), "the disk work left the caller's thread");
    }

    #[test]
    fn work_that_computes_runs_on_the_compute_pool() {
        let (sender, receiver) = futures_channel::oneshot::channel();
        let work = Box::pin(async move { sender.send(sw_compute::is_computing()).expect("the test waits") });
        Threads.spawn_computing("sw-job", work).expect("the pool has threads");
        assert_eq!(futures_lite::future::block_on(receiver), Ok(true), "a job takes turns with the others");
        let chart = crate::host::computing(&Threads, "sw-chart", sw_compute::is_computing);
        assert!(futures_lite::future::block_on(chart).expect("the work ran"), "so does work that blocks");
        let disk = crate::host::blocking(&Threads, "sw-disk", sw_compute::is_computing);
        assert!(!futures_lite::future::block_on(disk).expect("the work ran"), "the disk work waits for no turn");
    }
}
