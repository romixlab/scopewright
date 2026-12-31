//! Ctrl+C and SIGTERM end the runs in order: the agents are stopped and the folders of the benches removed.

use crate::Failed;
use tokio::runtime::Builder;
use tokio::sync::watch;

/// Tells every run whether the program is to stop.
#[derive(Debug, Clone)]
pub struct Stop(watch::Receiver<bool>);

impl Stop {
    /// One that a signal sets off. From now on a signal does not end the program by itself.
    ///
    /// # Errors
    ///
    /// When the system gives no signals.
    pub fn on_signal() -> Result<Self, Failed> {
        let runtime = Builder::new_current_thread().enable_all().build().map_err(Failed::at("no runtime"))?;
        let mut signals = {
            let _inside = runtime.enter();
            Signals::new().map_err(Failed::at("no signals"))?
        };
        let (told, stop) = watch::channel(false);
        std::thread::spawn(move || {
            runtime.block_on(signals.first());
            // no run is left to hear it when this fails
            let _heard = told.send(true);
        });
        Ok(Self(stop))
    }

    /// One that nothing sets off.
    pub fn never() -> Self {
        Self(watch::channel(false).1)
    }

    /// What `work` gives, unless the program is to stop first: `work` is dropped then, and what it started with it.
    ///
    /// # Errors
    ///
    /// When `work` fails or is stopped.
    pub async fn or<T>(&self, work: impl Future<Output = Result<T, Failed>>) -> Result<T, Failed> {
        let mut heard = self.0.clone();
        let stopped = async {
            if heard.wait_for(|is_stopped| *is_stopped).await.is_err() {
                // whoever could stop it is gone
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            biased;
            () = stopped => Err(Failed::new("stopped by a signal")),
            ended = work => ended,
        }
    }
}

/// The signals that ask the program to end.
struct Signals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
}

impl Signals {
    #[cfg(unix)]
    fn new() -> std::io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    #[cfg(not(unix))]
    fn new() -> std::io::Result<Self> {
        Ok(Self {})
    }

    #[cfg(unix)]
    async fn first(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }

    #[cfg(not(unix))]
    async fn first(&mut self) {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}
