//! The calls waiting for a person, watched without taking the actors' lock: a generation that moves whenever an
//! approval opens or settles, and a waker woken then.

use atomic_waker::AtomicWaker;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::Waker;

/// The generation of the approvals and the waker of the one watching them.
#[derive(Default)]
pub(crate) struct Watch {
    generation: AtomicU64,
    waker: AtomicWaker,
}

impl Watch {
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(crate) fn wake_with(&self, waker: &Waker) {
        self.waker.register(waker);
    }

    /// Moves the generation on and wakes the watcher. Called without the actors' lock held.
    pub(crate) fn moved(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Some(waker) = self.waker.take() {
            // The watcher is woken once per registration; it stays registered for the next move.
            self.waker.register(&waker);
            waker.wake();
        }
    }
}
