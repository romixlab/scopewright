//! The tasks that wait for one stream of a device.

use crate::lock::locked;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::task::{Wake, Waker};

/// The tasks of the readers of one stream. What the stream wakes, wakes them all, as any of them may leave.
#[derive(Default)]
pub(crate) struct Wakers(Mutex<BTreeMap<u64, Waker>>);

impl Wakers {
    /// Has `waker` woken for the reader `id`, in place of its last one.
    pub(crate) fn insert(&self, id: u64, waker: Waker) {
        locked(&self.0).insert(id, waker);
    }

    /// Wakes the reader `id` no more.
    pub(crate) fn remove(&self, id: u64) {
        locked(&self.0).remove(&id);
    }

    /// Wakes every reader but `one`, which goes on by itself.
    pub(crate) fn wake_but(&self, one: Option<u64>) {
        let others: Vec<Waker> = {
            let wakers = locked(&self.0);
            wakers.iter().filter(|(id, _)| Some(**id) != one).map(|(_, waker)| waker.clone()).collect()
        };
        others.into_iter().for_each(Waker::wake);
    }
}

impl Wake for Wakers {
    fn wake(self: Arc<Self>) {
        self.wake_but(None);
    }
}
