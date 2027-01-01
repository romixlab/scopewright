//! The turn of a thread: the core it computes on, and how it lets others go first.

use crate::pool::Shared;
use core::cell::RefCell;
use core::future::poll_fn;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::Poll;
use core::time::Duration;
use std::sync::Arc;
use std::thread::Thread;
use std::time::Instant;

/// Shortest time a thread computes before [give_way] hands its core on: many times what the change of threads costs.
const TURN_MIN: Duration = Duration::from_millis(5);

/// What a thread that computes knows of its turn.
struct Current {
    shared: Arc<Shared>,
    /// Whether it is a thread of the pool, in whose place another must work while it waits.
    is_worker: bool,
    since: Instant,
}

// spirit-level: allow(thread-local-state) a core belongs to a thread; this module alone sets it, for the life of a Turn
thread_local!(static CURRENT: RefCell<Option<Current>> = const { RefCell::new(None) });

/// A core of a pool, held by the thread that took it until this drops.
#[must_use = "the core goes back once this drops"]
pub struct Turn {
    /// `None` within another turn of the same thread, which holds the core.
    shared: Option<Arc<Shared>>,
    /// It is the thread's own.
    _not_send: core::marker::PhantomData<*const ()>,
}

impl Turn {
    /// The turn of this thread on a core of `shared` that it got already.
    pub(crate) fn begin(shared: Arc<Shared>, is_worker: bool) -> Self {
        let current = Current { shared: Arc::clone(&shared), is_worker, since: Instant::now() };
        CURRENT.with_borrow_mut(|held| *held = Some(current));
        Self { shared: Some(shared), _not_send: core::marker::PhantomData }
    }

    /// A turn within the one this thread has.
    pub(crate) fn within() -> Self {
        Self { shared: None, _not_send: core::marker::PhantomData }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(shared) = self.shared.take() {
            CURRENT.with_borrow_mut(Option::take);
            shared.release();
        }
    }
}

/// Whether the calling thread computes on a pool, at low priority: a thread it starts may inherit that.
pub fn is_computing() -> bool {
    CURRENT.with_borrow(Option::is_some)
}

/// Lets the work that waits for a core go first, when the calling thread computes on a pool and had its core for a while;
/// else it returns at once. Cheap enough for every step of a loop.
///
/// It may wait for a turn of every other job: never call it with a lock held that a thread outside the pool takes.
pub fn give_way() {
    let waiting = CURRENT.with_borrow(|held| {
        let current = held.as_ref()?;
        let is_due = current.shared.is_wanted() && current.since.elapsed() >= TURN_MIN;
        is_due.then(|| (Arc::clone(&current.shared), current.is_worker))
    });
    let Some((shared, is_worker)) = waiting else { return };
    shared.pause(is_worker);
    CURRENT.with_borrow_mut(|held| {
        if let Some(current) = held {
            current.since = Instant::now();
        }
    });
}

/// Goes on in the next turn of this job: at once where no other waits for a core, or outside a pool.
pub async fn next_turn() {
    let mut is_over = !CURRENT.with_borrow(|held| held.as_ref().is_some_and(|current| current.shared.is_wanted()));
    poll_fn(|cx| {
        if core::mem::replace(&mut is_over, true) {
            return Poll::Ready(());
        }
        // it goes to the end of the line
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
}

/// A thread that waits for a core.
pub(crate) struct Waiter {
    thread: Thread,
    is_granted: AtomicBool,
}

impl Waiter {
    /// The calling thread, which is to [wait](Self::wait).
    pub(crate) fn here() -> Arc<Self> {
        Arc::new(Self {
            thread: std::thread::current(),
            is_granted: AtomicBool::new(false),
        })
    }

    /// Gives it a core.
    pub(crate) fn grant(&self) {
        self.is_granted.store(true, Ordering::Release);
        self.thread.unpark();
    }

    /// Waits for the core.
    pub(crate) fn wait(&self) {
        while !self.is_granted.load(Ordering::Acquire) {
            std::thread::park();
        }
    }
}
