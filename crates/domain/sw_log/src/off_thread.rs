//! Work on a file or the network, away from the thread that draws and from those that serve the calls.

use std::io;

/// Runs `work` on a thread called `name` and waits for its answer. The work goes on to its end when nobody waits.
///
/// # Errors
///
/// When the thread did not start, or ended without an answer.
#[cfg(not(target_arch = "wasm32"))]
pub fn off_thread<T, W>(name: &str, work: W) -> impl Future<Output = io::Result<T>> + Send + use<T, W>
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
{
    let (answer, answered) = futures_channel::oneshot::channel();
    let run = move || {
        // a caller that is gone wants no answer
        answer.send(work()).ok();
    };
    let started = std::thread::Builder::new().name(name.to_owned()).spawn(run);
    async move {
        started?;
        answered.await.map_err(io::Error::other)
    }
}

/// Runs `work` at once: a page has one thread.
///
/// # Errors
///
/// Never.
#[cfg(target_arch = "wasm32")]
pub fn off_thread<T, W>(_name: &str, work: W) -> impl Future<Output = io::Result<T>> + Send + use<T, W>
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
{
    core::future::ready(Ok(work()))
}
