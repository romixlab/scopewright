//! Work that stops once nobody waits for its answer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// One question being answered: dropped with its caller's wait, it stops the question.
#[derive(Debug, Default)]
pub struct Asked {
    /// Set once nobody waits for the answer.
    pub stop: Arc<AtomicBool>,
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
