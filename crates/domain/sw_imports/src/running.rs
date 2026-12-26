//! Work on a file that a window waits for without waiting in a frame.

use futures_channel::oneshot::Receiver;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use sw_data::import::{ImportError, Progress};
use ww_si::Ppm;

/// What stands for a progress that is not known.
const UNKNOWN: u32 = u32::MAX;

/// What the work and the one who waits for it tell each other.
#[derive(Debug)]
pub(crate) struct Told {
    done: AtomicU32,
    stop: AtomicBool,
}

impl Told {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self { done: AtomicU32::new(UNKNOWN), stop: AtomicBool::new(false) })
    }

    /// Whether the work is to stop.
    pub(crate) fn stops(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub(crate) fn went_on(&self, done: Option<Ppm<u32>>) {
        self.done.store(done.map_or(UNKNOWN, Ppm::get), Ordering::Release);
    }
}

/// How much of the file `progress` is; `None` for an empty one.
pub(crate) fn share(progress: Progress) -> Option<Ppm<u32>> {
    let read = u128::from(progress.read.min(progress.of).get());
    let millionths = read.checked_mul(1_000_000)?.checked_div(u128::from(progress.of.get()))?;
    u32::try_from(millionths).ok().map(Ppm::new)
}

/// Work on a file that goes on, on a thread of its own. Dropped, it is asked to stop, unless it is an import.
#[derive(Debug)]
pub struct Running<T> {
    told: Arc<Told>,
    /// `None` once the answer was given.
    answer: Option<Receiver<Result<T, ImportError>>>,
    /// Whether nobody needs its answer once this is dropped.
    ends_with_it: bool,
}

impl<T> Running<T> {
    /// A look, which nobody needs once this is dropped.
    pub(crate) fn look(told: Arc<Told>, answer: Receiver<Result<T, ImportError>>) -> Self {
        Self { told, answer: Some(answer), ends_with_it: true }
    }

    /// An import, which goes on by itself.
    pub(crate) fn import(told: Arc<Told>, answer: Receiver<Result<T, ImportError>>) -> Self {
        Self { told, answer: Some(answer), ends_with_it: false }
    }

    /// How far it is; `None` where that is not known.
    pub fn done(&self) -> Option<Ppm<u32>> {
        let done = self.told.done.load(Ordering::Acquire);
        (done != UNKNOWN).then(|| Ppm::new(done))
    }

    /// Asks it to stop. It is still answered.
    pub fn stop(&self) {
        self.told.stop.store(true, Ordering::Release);
    }

    /// What it came to, once; `None` while it goes on. Never waits.
    pub fn poll(&mut self) -> Option<Result<T, ImportError>> {
        let came = match self.answer.as_mut()?.try_recv() {
            Ok(None) => return None,
            Ok(Some(came)) => came,
            Err(gone) => Err(ImportError::Gone { why: gone.to_string() }),
        };
        self.answer = None;
        Some(came)
    }
}

impl<T> Drop for Running<T> {
    fn drop(&mut self) {
        if self.ends_with_it {
            self.stop();
        }
    }
}
