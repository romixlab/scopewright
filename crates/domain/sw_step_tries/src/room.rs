//! The memory that the results of tries take until they are answered.

use crate::work::Caller;
use core::cell::Cell;
use std::sync::{Arc, Mutex, MutexGuard};
use ww_si::Bytes;

/// Most memory the result of one try takes, before its first rows are answered.
pub const TRY_BYTES_MAX: Bytes<u64> = Bytes::new(64 << 20);
/// Most memory the results of all tries that run take together.
const TRIES_BYTES_MAX: Bytes<u64> = Bytes::new(256 << 20);
/// Most of it that the tries of one agent or tool take, its scripts counted with it, or those of the scripts of one person.
const TRIES_BYTES_OF_ONE_MAX: Bytes<u64> = Bytes::new(128 << 20);
/// Most of it that all take who are no person: the rest, room for a whole try, is kept for the person.
const TRIES_BYTES_OF_OTHERS_MAX: Bytes<u64> = Bytes::new(192 << 20);
const _: () = assert!(TRY_BYTES_MAX.get() <= TRIES_BYTES_OF_ONE_MAX.get(), "one try fits");
const _: () = assert!(
    TRIES_BYTES_OF_ONE_MAX.get() + TRY_BYTES_MAX.get() <= TRIES_BYTES_OF_OTHERS_MAX.get(),
    "one agent leaves room for a try of another"
);
const _: () = assert!(
    TRIES_BYTES_OF_OTHERS_MAX.get() + TRY_BYTES_MAX.get() <= TRIES_BYTES_MAX.get(),
    "a part is the person's"
);

/// What the results of the tries that run take: an entry for each share that takes some.
#[derive(Debug, Default)]
pub struct Memory(Mutex<Vec<(Caller, Bytes<u64>)>>);

impl Memory {
    fn parts(&self) -> MutexGuard<'_, Vec<(Caller, Bytes<u64>)>> {
        self.0.lock().expect("a panic while the memory was counted poisoned it")
    }

    /// Gives `more` to the share of `caller`; `false`, and nothing given, where that is over a limit.
    fn give(&self, caller: Caller, more: Bytes<u64>) -> bool {
        let mut parts = self.parts();
        let with_more = |counts: &dyn Fn(Caller) -> bool| {
            let counted = parts.iter().filter(|(of, _)| counts(*of));
            counted.fold(more, |sum, (_, taken)| sum.saturating_add(*taken))
        };
        let is_over_all = with_more(&|_| true) > TRIES_BYTES_MAX;
        let is_over_others = with_more(&|of| !of.is_person) > TRIES_BYTES_OF_OTHERS_MAX;
        let is_over_own = with_more(&|of| of.shares_with(caller)) > TRIES_BYTES_OF_ONE_MAX;
        if is_over_all || !caller.is_person && (is_over_others || is_over_own) {
            return false;
        }
        match parts.iter_mut().find(|(of, _)| of.shares_with(caller)) {
            Some((_, taken)) => *taken = taken.saturating_add(more),
            None => parts.push((caller, more)),
        }
        true
    }

    /// Takes `taken` back from the share of `caller`.
    fn free(&self, caller: Caller, taken: Bytes<u64>) {
        let mut parts = self.parts();
        if let Some((_, all)) = parts.iter_mut().find(|(of, _)| of.shares_with(caller)) {
            *all = all.saturating_sub(taken);
        }
        parts.retain(|(_, left)| *left > Bytes::new(0));
    }
}

/// Which limit a result went over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// [TRY_BYTES_MAX]: it is too large for a try.
    One,
    /// A limit of several tries together: it may fit once others ended.
    All,
}

/// The part of the [Memory] that one try takes; dropped, it is free again.
#[derive(Debug)]
pub struct Room {
    all: Arc<Memory>,
    caller: Caller,
    taken: Cell<Bytes<u64>>,
    over: Cell<Option<Over>>,
}

impl Room {
    /// The part of `all` that a try of `caller` takes: nothing yet.
    pub fn new(all: &Arc<Memory>, caller: Caller) -> Self {
        Self {
            all: Arc::clone(all),
            caller,
            taken: Cell::new(Bytes::new(0)),
            over: Cell::new(None),
        }
    }

    /// Takes `more`; `false` where that is over a limit.
    pub fn takes(&self, more: Bytes<u64>) -> bool {
        let own = self.taken.get().saturating_add(more);
        if own > TRY_BYTES_MAX {
            self.over.set(Some(Over::One));
            return false;
        }
        if !self.all.give(self.caller, more) {
            self.over.set(Some(Over::All));
            return false;
        }
        self.taken.set(own);
        true
    }

    /// Gives back all but `held`: what was made before was put in the place of older rows, and those are gone.
    pub fn holds(&self, held: Bytes<u64>) {
        let taken = self.taken.get();
        self.all.free(self.caller, taken.saturating_sub(held));
        self.taken.set(taken.min(held));
    }

    /// The limit that ended it, if one did.
    pub fn over(&self) -> Option<Over> {
        self.over.get()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.all.free(self.caller, self.taken.get());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use sw_api_types::ActorId;

    const AGENT: Caller = caller(1, false);
    const PERSON: Caller = caller(9, true);

    const fn caller(id: u64, is_person: bool) -> Caller {
        Caller { id: ActorId(id), counts_to: ActorId(id), is_person }
    }

    /// The tries of `caller` that take as much as one may, until one more gets no room, and that one.
    fn fill(memory: &Arc<Memory>, caller: Caller) -> (Vec<Room>, Room) {
        let mut full = Vec::new();
        loop {
            let next = Room::new(memory, caller);
            if !next.takes(TRY_BYTES_MAX) {
                return (full, next);
            }
            full.push(next);
            assert!(full.len() < 100, "no limit");
        }
    }

    #[test]
    fn one_try_has_a_limit_and_all_together_another() {
        let memory = Arc::new(Memory::default());
        let part = Bytes::new(TRY_BYTES_MAX.get() / 2);
        let one = Room::new(&memory, PERSON);
        assert!(one.takes(part), "the first part");
        assert!(one.takes(part), "up to its limit");
        assert!(!one.takes(Bytes::new(1)), "and no byte more");
        assert_eq!(one.over(), Some(Over::One));

        let (others, refused) = fill(&memory, PERSON);
        assert!(!others.is_empty(), "more than one runs");
        assert_eq!(refused.over(), Some(Over::All));
        drop(one);
        assert!(refused.takes(TRY_BYTES_MAX), "one that ended frees its part");
        drop((others, refused));
        assert!(memory.parts().is_empty(), "all is free again");
    }

    #[test]
    fn an_agent_leaves_memory_for_others_and_all_agents_leave_some_for_the_person() {
        let memory = Arc::new(Memory::default());
        let (own, refused) = fill(&memory, AGENT);
        assert_eq!(refused.over(), Some(Over::All));
        let script = Caller { id: ActorId(5), ..AGENT };
        assert!(!Room::new(&memory, script).takes(Bytes::new(1)), "its script has no share of its own");
        let others: Vec<_> = (2..5).map(|id| fill(&memory, caller(id, false)).0).collect();
        assert!(!others[0].is_empty(), "another agent has room for a try");
        assert!(others[2].is_empty(), "the part of all agents is full");
        let person = Room::new(&memory, PERSON);
        assert!(person.takes(TRY_BYTES_MAX), "a whole try of the person fits");
        drop(own);
        assert!(refused.takes(TRY_BYTES_MAX), "its share is free again");
    }
}
