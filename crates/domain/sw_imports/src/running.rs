//! Work on a file that a window waits for without waiting in a frame.

use crate::host::ImportHost;
use core::ops::ControlFlow;
use futures_channel::oneshot::{self, Receiver};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use sw_api_types::ActorId;
use sw_data::import::{ImportError, Progress};
use sw_import_csv::RowCount;
use ww_si::{Bytes, Ppm};

/// What stands for a progress that is not known.
const UNKNOWN: u32 = u32::MAX;

/// The name of a look's work, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const LOOK_TASK: &str = "sw-import-look";
/// How far work is that cannot tell.
pub(crate) const NOTHING: Progress = Progress { read: Bytes::new(0), of: Bytes::new(0), rows: RowCount::new(0) };

/// Runs `work` for `actor` on a thread, for a window or a call that may go away: it is told to end once that did, or once
/// `actor` is stopped.
pub(crate) fn away<T: Send + 'static>(
    host: &Arc<dyn ImportHost>,
    actor: ActorId,
    work: impl FnOnce(&dyn Fn(Progress) -> ControlFlow<()>) -> Result<T, ImportError> + Send + 'static,
) -> Running<T> {
    let (answers, answer) = oneshot::channel();
    let told = Told::new();
    let (tells, asks) = (Arc::clone(&told), Arc::clone(host));
    let run = move || {
        let go = |progress| {
            tells.went_on(share(progress));
            let is_over = tells.stops() || !asks.goes_on(actor);
            if is_over {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        // a window gone meanwhile wants no answer
        answers.send(work(&go)).ok();
    };
    match host.tasks().blocking(LOOK_TASK, Box::new(run)) {
        Ok(()) => Running::look(told, answer),
        Err(error) => {
            let (answers, answer) = oneshot::channel();
            answers.send(Err(ImportError::Start(error))).ok();
            Running::look(told, answer)
        }
    }
}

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

    /// Waits for what it comes to. A look ends where this is dropped before.
    ///
    /// # Errors
    ///
    /// Those of the work.
    pub async fn ended(mut self) -> Result<T, ImportError> {
        let gone = || Err(ImportError::Gone { why: "it was answered before".to_owned() });
        let Some(answer) = &mut self.answer else { return gone() };
        answer.await.unwrap_or_else(|gone| Err(ImportError::Gone { why: gone.to_string() }))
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
