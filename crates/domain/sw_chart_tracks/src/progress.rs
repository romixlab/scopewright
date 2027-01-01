//! How far a job is, and whether it is to stop.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use ww_si::Count;
use ww_si::units::Item;

/// Items of a track read between two looks whether to stop.
pub const READ_A_STEP: usize = 65_536;

/// How far a job is, and whether it is to stop: shared with the thread it runs on.
#[derive(Debug, Default)]
pub struct Progress {
    stopped: AtomicBool,
    read: AtomicU64,
}

impl Progress {
    /// Stops the job at its next step.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    /// Whether it was asked to stop.
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Items read since it started.
    pub fn read(&self) -> u64 {
        self.read.load(Ordering::Relaxed)
    }

    /// Adds `items` just read, and lets the other jobs of the compute pool have their turns (PLAT-88).
    pub(crate) fn add(&self, items: Count<Item, u64>) {
        self.read.fetch_add(items.get(), Ordering::Relaxed);
        sw_compute::give_way();
    }
}
