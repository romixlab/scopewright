//! Streams where the last value wins: a reader that falls behind gets the newest value, never a backlog.

use futures_lite::Stream;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll, Waker};
use wire_weaver::call::Error;

/// The value a reader has not taken yet, and who waits for it.
struct Slot<T> {
    value: Option<T>,
    waker: Option<Waker>,
}

/// The readers of one value; past `MAX` readers, a new one replaces the oldest, whose stream then ends.
pub(crate) struct Watchers<T, const MAX: usize> {
    slots: Vec<Weak<Mutex<Slot<T>>>>,
}

impl<T, const MAX: usize> Default for Watchers<T, MAX> {
    fn default() -> Self {
        Self { slots: Vec::new() }
    }
}

impl<T: Clone, const MAX: usize> Watchers<T, MAX> {
    /// A new reader, whose first value is `now`.
    pub(crate) fn watch(&mut self, now: T) -> Latest<T> {
        self.slots.retain(|slot| slot.strong_count() > 0);
        if self.slots.len() >= MAX {
            self.slots.remove(0);
        }
        let slot = Arc::new(Mutex::new(Slot { value: Some(now), waker: None }));
        self.slots.push(Arc::downgrade(&slot));
        Latest { slot }
    }

    /// Gives `value` to every reader, in place of a value it has not taken.
    pub(crate) fn publish(&mut self, value: &T) {
        self.slots.retain(|slot| {
            let Some(slot) = slot.upgrade() else {
                return false;
            };
            let mut slot = crate::locked(&slot);
            slot.value = Some(value.clone());
            if let Some(waker) = slot.waker.take() {
                waker.wake();
            }
            true
        });
    }
}

/// One reader's stream: the newest value it has not taken; it ends when its [Watchers] drop it.
pub(crate) struct Latest<T> {
    slot: Arc<Mutex<Slot<T>>>,
}

impl<T> Stream for Latest<T> {
    type Item = Result<T, Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut slot = crate::locked(&self.slot);
        if let Some(value) = slot.value.take() {
            return Poll::Ready(Some(Ok(value)));
        }
        if Arc::weak_count(&self.slot) == 0 {
            return Poll::Ready(None);
        }
        slot.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::Watchers;
    use futures_lite::{StreamExt, future};

    #[test]
    fn a_reader_behind_gets_the_newest_value() {
        let mut watchers = Watchers::<u32, 2>::default();
        let mut reader = watchers.watch(1);
        watchers.publish(&2);
        watchers.publish(&3);
        let first = future::block_on(reader.next()).and_then(Result::ok);
        assert_eq!(first, Some(3), "the newest value replaced the ones not taken");
        assert!(future::block_on(future::poll_once(reader.next())).is_none(), "nothing new: it waits");
    }

    #[test]
    fn a_reader_past_the_limit_replaces_the_oldest() {
        let mut watchers = Watchers::<u32, 1>::default();
        let mut oldest = watchers.watch(1);
        let _newest = watchers.watch(1);
        assert_eq!(future::block_on(oldest.next()).and_then(Result::ok), Some(1), "its value stays");
        assert!(future::block_on(oldest.next()).is_none(), "then its stream ends");
    }
}
