//! How many calls of a kind work at once, each on a thread of its own.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// The calls of a kind that work now.
#[derive(Debug, Default)]
pub struct AtOnce(Arc<AtomicU8>);

/// The place of one of them, given back once its thread is done.
#[derive(Debug)]
pub struct Place(Arc<AtomicU8>);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl AtOnce {
    /// A place for one more; none while `max` work.
    pub fn place(&self, max: u8) -> Option<Place> {
        let more = |working: u8| (working < max).then_some(working + 1);
        let taken = self.0.try_update(Ordering::Relaxed, Ordering::Relaxed, more);
        taken.is_ok().then(|| Place(Arc::clone(&self.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::AtOnce;

    #[test]
    fn a_place_is_free_again_once_its_call_is_done() {
        let calls = AtOnce::default();
        let mut places: Vec<_> = (0..4).map(|_| calls.place(4).expect("free")).collect();
        assert!(calls.place(4).is_none(), "all are taken");
        places.pop();
        assert!(calls.place(4).is_some());
    }
}
