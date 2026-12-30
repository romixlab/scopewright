//! Room on the disk for what an import writes.

use std::sync::{Mutex, PoisonError};
use ww_si::Bytes;

/// The disk is asked again after so many bytes: 64 MiB.
const ASK_AFTER: Bytes<u64> = Bytes::new(64 << 20);

/// Says before each write whether there is room, by `free`, the bytes the disk has: `None` where nobody knows. It asks
/// seldom, as a write comes every few milliseconds.
#[must_use]
pub fn may_write(free: impl Fn() -> Option<Bytes<u64>> + Send + Sync + 'static) -> impl Fn(Bytes<u64>) -> bool + Send + Sync {
    // what may be written before the disk is asked again
    let left = Mutex::new(0_u64);
    move |bytes| {
        let mut left = left.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(rest) = left.checked_sub(bytes.get()) {
            *left = rest;
            return true;
        }
        let rest = free().map_or(Some(ASK_AFTER.get()), |free| free.get().checked_sub(bytes.get()));
        *left = rest.unwrap_or(0).min(ASK_AFTER.get());
        rest.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::{ASK_AFTER, may_write};
    use core::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;
    use ww_si::Bytes;

    #[test]
    fn the_disk_is_asked_seldom_and_a_full_one_refuses() {
        let (free, asked) = (Arc::new(AtomicU64::new(ASK_AFTER.get() * 2)), Arc::new(AtomicU64::new(0)));
        let (has, count) = (Arc::clone(&free), Arc::clone(&asked));
        let may = may_write(move || {
            count.fetch_add(1, Ordering::Relaxed);
            Some(Bytes::new(has.load(Ordering::Relaxed)))
        });
        assert!((0..100).all(|_| may(Bytes::new(1000))));
        assert_eq!(asked.load(Ordering::Relaxed), 1, "once for many writes");
        free.store(500, Ordering::Relaxed);
        assert!(!may(ASK_AFTER), "asked again, and it is full");
        assert!(may(Bytes::new(400)), "a smaller one still fits");
        assert!(!may(Bytes::new(1000)));
        assert!(may_write(|| None)(Bytes::new(u64::MAX)), "nobody knows");
    }
}
