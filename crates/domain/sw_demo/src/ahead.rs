//! Work done ahead of the frame that needs it: the loop runs on the UI's thread, and a scene's begin or a heat map's
//! count takes several frames' time there.

use crate::DemoError;

/// Work that runs on a thread of its own until [Ahead::take]. The browser has no thread for it: there it runs when it
/// is taken.
pub(crate) struct Ahead<T> {
    #[cfg(not(target_arch = "wasm32"))]
    running: std::thread::JoinHandle<Result<T, DemoError>>,
    #[cfg(target_arch = "wasm32")]
    work: Box<dyn FnOnce() -> Result<T, DemoError> + Send>,
}

impl<T: Send + 'static> Ahead<T> {
    /// Starts `work`.
    ///
    /// # Errors
    ///
    /// [DemoError::Thread] when the OS gives no thread.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn start(work: impl FnOnce() -> Result<T, DemoError> + Send + 'static) -> Result<Self, DemoError> {
        let thread = std::thread::Builder::new().name("sw-demo-ahead".to_owned());
        Ok(Self { running: thread.spawn(work).map_err(DemoError::Thread)? })
    }

    /// Keeps `work` for [Self::take].
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn start(work: impl FnOnce() -> Result<T, DemoError> + Send + 'static) -> Result<Self, DemoError> {
        Ok(Self { work: Box::new(work) })
    }

    /// What the work made, waiting for what is left of it: none once it had its time ahead. So the loop shows the same
    /// at the same step whatever the PC's speed.
    ///
    /// # Errors
    ///
    /// The work's own.
    pub(crate) fn take(self) -> Result<T, DemoError> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.running.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        #[cfg(target_arch = "wasm32")]
        return (self.work)();
    }
}
