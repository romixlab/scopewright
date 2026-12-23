//! What moved among the actors, told after their lock is let go: to a follower, and for the calls waiting for a
//! person as a generation that is read without the lock, with the wakers of all who watch them woken then.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::task::Waker;
use sw_api_types::ApprovalId;

/// Most watchers of the waiting calls at once: the app's shell and one per tile that shows an agent.
pub const WATCHERS_MAX: usize = 256;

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

/// [WATCHERS_MAX] watch the waiting calls already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchersFull;

impl fmt::Display for WatchersFull {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{WATCHERS_MAX} views watch the waiting calls already")
    }
}

impl std::error::Error for WatchersFull {}

/// One who watches the waiting calls, given by [Actors::wake_on_waiting](crate::Actors::wake_on_waiting): its waker is
/// woken until this is dropped.
#[must_use = "dropping it ends the wakes"]
#[derive(Debug)]
pub struct Watching {
    id: u64,
    watchers: Weak<Mutex<Watchers>>,
}

impl Drop for Watching {
    fn drop(&mut self) {
        if let Some(watchers) = self.watchers.upgrade() {
            lock(&watchers).wakers.retain(|(id, _)| *id != self.id);
        }
    }
}

/// The wakers of all who watch, each with the number of its [Watching].
#[derive(Debug, Default)]
struct Watchers {
    next: u64,
    wakers: Vec<(u64, Waker)>,
}

fn lock(watchers: &Mutex<Watchers>) -> MutexGuard<'_, Watchers> {
    // one that panicked while it held them left the list whole
    watchers.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The generation of the approvals and those who watch them.
#[derive(Default)]
pub(crate) struct Watch {
    generation: AtomicU64,
    watchers: Arc<Mutex<Watchers>>,
}

impl Watch {
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(crate) fn wake_with(&self, waker: Waker) -> Result<Watching, WatchersFull> {
        let mut watchers = lock(&self.watchers);
        if watchers.wakers.len() >= WATCHERS_MAX {
            return Err(WatchersFull);
        }
        let id = watchers.next;
        watchers.next += 1;
        watchers.wakers.push((id, waker));
        Ok(Watching { id, watchers: Arc::downgrade(&self.watchers) })
    }

    /// Tells what `moved`, to `follower` too. Called without the actors' lock held.
    pub(crate) fn tell(&self, moved: &[Moved], follower: Option<&Follower>) {
        if moved.iter().any(|moved| matches!(moved, Moved::Approval(_))) {
            self.waiting_moved();
        }
        if let Some(follower) = follower {
            moved.iter().copied().for_each(&**follower);
        }
    }

    /// Moves the generation on and wakes the watchers, their lock let go first: a waker may drop its [Watching].
    fn waiting_moved(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        let wakers: Vec<Waker> = lock(&self.watchers).wakers.iter().map(|(_, waker)| waker.clone()).collect();
        wakers.into_iter().for_each(Waker::wake);
    }
}
