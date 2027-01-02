//! The one pool all analysis work runs on: as many cores as the machine has or a setting says, at low priority, in turns
//! between the jobs (PLAT-88).
//!
//! [shared] is the pool of the process. A job is [spawned](Pool::spawn) or [run](Pool::run) on it, or takes its turn on a
//! thread of its own ([Pool::enter]); [Pool::for_each] spreads the parts of one piece over the cores that are free. Work
//! goes in pieces: between two of them [next_turn] and [give_way] let the next in line go first, so a long job never keeps
//! a short one waiting until its end.
//!
//! # A recording is never slowed
//!
//! - The threads that write a recording, serve a device and draw the window are not of this pool, and nothing they do
//!   waits for it.
//! - The pool's threads run at [low priority](lower_priority), so the system takes their core the moment another thread
//!   of the app wants it.
//! - A recording calls one thing of this crate, the waker of a job that waits for its samples. It puts the job in line,
//!   under a lock held for a few instructions and never while work runs.

#[cfg(not(target_arch = "wasm32"))]
mod crew;
#[cfg(not(target_arch = "wasm32"))]
mod pool;
mod priority;
#[cfg(not(target_arch = "wasm32"))]
mod task;
#[cfg(not(target_arch = "wasm32"))]
mod turn;
#[cfg(target_arch = "wasm32")]
mod web;

use core::pin::Pin;
use std::sync::LazyLock;

#[cfg(not(target_arch = "wasm32"))]
pub use pool::Pool;
pub use priority::lower_priority;
#[cfg(not(target_arch = "wasm32"))]
pub use turn::{Turn, give_way, is_computing, next_turn};
#[cfg(target_arch = "wasm32")]
pub use web::{Pool, Turn, give_way, is_computing, next_message, next_turn};

pub use exact_units::Count;

exact_units::unit! {
    /// A count of threads that compute at once.
    pub struct Thread = "thread", base;
}

/// A job that waits between its pieces.
pub type Work = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Most threads a pool has, whatever is asked for.
pub const THREADS_MAX: Count<Thread, u32> = Count::new(1024);

/// The pool of the process, with the [threads of the machine](machine_threads) until it is told otherwise. Its threads
/// start with the first job.
pub fn shared() -> &'static Pool {
    static SHARED: LazyLock<Pool> = LazyLock::new(|| Pool::new(machine_threads()));
    &SHARED
}

/// The threads this machine runs at once, as far as the system lets this process; 1 where it does not tell.
pub fn machine_threads() -> Count<Thread, u32> {
    let threads = std::thread::available_parallelism().map_or(1, core::num::NonZeroUsize::get);
    Count::new(u32::try_from(threads).unwrap_or(THREADS_MAX.get()))
}
