//! The memory that the results of tries take until they are answered.

use core::cell::Cell;
use std::sync::{Arc, Mutex};
use sw_session_host::lock::locked;
use ww_si::Bytes;

/// Most memory the result of one try takes, before its first rows are answered.
pub(super) const TRY_BYTES_MAX: Bytes<u64> = Bytes::new(64 << 20);
/// Most memory the results of all tries that run take together.
const TRIES_BYTES_MAX: Bytes<u64> = Bytes::new(256 << 20);

/// What the results of the tries that run take together.
#[derive(Default)]
pub(super) struct Memory(Mutex<Bytes<u64>>);

/// Which limit a result went over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Over {
    /// [TRY_BYTES_MAX]: it is too large for a try.
    One,
    /// [TRIES_BYTES_MAX]: it may fit once others ended.
    All,
}

/// The part of the [Memory] that one try takes; dropped, it is free again.
pub(super) struct Room {
    all: Arc<Memory>,
    taken: Cell<Bytes<u64>>,
    over: Cell<Option<Over>>,
}

impl Room {
    pub(super) fn new(all: &Arc<Memory>) -> Self {
        Self {
            all: Arc::clone(all),
            taken: Cell::new(Bytes::new(0)),
            over: Cell::new(None),
        }
    }

    /// Takes `more`; `false` where that is over a limit.
    pub(super) fn takes(&self, more: Bytes<u64>) -> bool {
        let own = self.taken.get().saturating_add(more);
        if own > TRY_BYTES_MAX {
            self.over.set(Some(Over::One));
            return false;
        }
        let mut all = locked(&self.all.0);
        let together = all.saturating_add(more);
        if together > TRIES_BYTES_MAX {
            self.over.set(Some(Over::All));
            return false;
        }
        *all = together;
        self.taken.set(own);
        true
    }

    /// The limit that ended it, if one did.
    pub(super) fn over(&self) -> Option<Over> {
        self.over.get()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let mut all = locked(&self.all.0);
        *all = Bytes::new(all.get().saturating_sub(self.taken.get().get()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_try_has_a_limit_and_all_together_another() {
        let memory = Arc::new(Memory::default());
        let part = Bytes::new(TRY_BYTES_MAX.get() / 2);
        let one = Room::new(&memory);
        assert!(one.takes(part) && one.takes(part), "up to its limit");
        assert!(!one.takes(Bytes::new(1)), "and no byte more");
        assert_eq!(one.over(), Some(Over::One));

        let mut others = Vec::new();
        let refused = loop {
            let next = Room::new(&memory);
            if !next.takes(TRY_BYTES_MAX) {
                break next;
            }
            others.push(next);
            assert!(others.len() < 100, "no limit");
        };
        assert!(!others.is_empty(), "more than one runs");
        assert_eq!(refused.over(), Some(Over::All));
        drop(one);
        assert!(refused.takes(TRY_BYTES_MAX), "one that ended frees its part");
        drop((others, refused));
        assert_eq!(*locked(&memory.0), Bytes::new(0), "all is free again");
    }
}
