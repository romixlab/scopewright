//! What moved among the actors, told after their lock is let go: to a follower, and for the calls waiting for a
//! person as a generation that is read without the lock, with a waker woken then.

use atomic_waker::AtomicWaker;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Waker;
use sw_api_types::ApprovalId;

/// What moved among the actors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// The connected actors, whether one is stopped, or the policy.
    Actors,
    /// The grants.
    Grants,
    /// An approval opened or settled.
    Approval(ApprovalId),
}

/// What [Actors](crate::Actors) calls with each thing that moved, on the thread that moved it.
pub type Follower = Arc<dyn Fn(Moved) + Send + Sync>;

/// The generation of the approvals and the waker of the one watching them.
#[derive(Default)]
pub(crate) struct Watch {
    generation: AtomicU64,
    waker: AtomicWaker,
    follower: Mutex<Option<Follower>>,
}

impl Watch {
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(crate) fn wake_with(&self, waker: &Waker) {
        self.waker.register(waker);
    }

    pub(crate) fn follow_with(&self, follower: Follower) {
        *self.follower() = Some(follower);
    }

    fn follower(&self) -> std::sync::MutexGuard<'_, Option<Follower>> {
        self.follower.lock().expect("a panic while the follower was held poisoned it")
    }

    /// Tells what `moved`. Called without the actors' lock held.
    pub(crate) fn tell(&self, moved: &[Moved]) {
        if moved.iter().any(|moved| matches!(moved, Moved::Approval(_))) {
            self.waiting_moved();
        }
        if moved.is_empty() {
            return;
        }
        let follower = self.follower().clone();
        if let Some(follower) = follower {
            moved.iter().copied().for_each(&*follower);
        }
    }

    /// Moves the generation on and wakes the watcher.
    fn waiting_moved(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Some(waker) = self.waker.take() {
            // The watcher is woken once per registration; it stays registered for the next move.
            self.waker.register(&waker);
            waker.wake();
        }
    }
}
