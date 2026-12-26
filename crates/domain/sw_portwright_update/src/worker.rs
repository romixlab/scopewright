//! The thread an update runs on.

use crate::{ThreadError, UpdateError};
use futures_channel::oneshot;
use std::io;
use tokio::runtime::{Builder, Runtime};

/// Threads of the runtime: one serves the link to the dongle while the other works.
const RUNTIME_THREADS: usize = 2;

/// Runs `work` on a thread called `name` with a runtime of its own, and waits for its answer. The work goes on to its
/// end when the wait is dropped: a write that stops half way leaves the dongle without firmware.
pub(crate) async fn on_thread<T, F>(name: &str, work: impl FnOnce() -> F + Send + 'static) -> Result<T, UpdateError>
where
    F: Future<Output = Result<T, UpdateError>>,
    T: Send + 'static,
{
    let (answer, answered) = oneshot::channel();
    let run = move || {
        let result = runtime()
            .map_err(|error| ThreadError::Start(error).into())
            .and_then(|runtime| runtime.block_on(work()));
        // a caller that is gone wants no answer
        answer.send(result).ok();
    };
    std::thread::Builder::new().name(name.to_owned()).spawn(run).map_err(ThreadError::Start)?;
    answered.await.map_err(ThreadError::Ended)?
}

fn runtime() -> io::Result<Runtime> {
    Builder::new_multi_thread().worker_threads(RUNTIME_THREADS).enable_all().build()
}
