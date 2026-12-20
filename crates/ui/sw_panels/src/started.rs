//! Promises a panel starts apart from its feed: opens, edits, the steps of a dialog.

use crate::Failed;
use ve_basics::calls::Full;
use ve_basics::calls::im_promise::{Failure, Promise};

/// Most promises a [Started] holds at once by default; one more is refused with [Full].
pub const STARTED_MAX: usize = 16;

/// Promises a panel started apart from its feed, each answered once in [Started::poll]; at most a bound wait at once.
pub struct Started<T, E = Failed> {
    waiting: Vec<Promise<T, E>>,
    max: usize,
}

impl<T, E> Default for Started<T, E> {
    fn default() -> Self {
        Self::with_max(STARTED_MAX)
    }
}

impl<T, E> Started<T, E> {
    /// None yet; at most [STARTED_MAX] wait at once.
    pub fn new() -> Self {
        Self::default()
    }

    /// None yet; at most `max` wait at once.
    pub fn with_max(max: usize) -> Self {
        Self { waiting: Vec::new(), max }
    }

    /// Starts the promise `make` makes.
    ///
    /// # Errors
    ///
    /// [Full] when as many wait as may; `make` is not called, so nothing starts.
    pub fn start(&mut self, make: impl FnOnce() -> Promise<T, E>) -> Result<(), Full> {
        if self.waiting.len() >= self.max {
            return Err(Full { max: self.max });
        }
        self.waiting.push(make());
        Ok(())
    }

    /// How the promises that ended since the last call ended, in the order they were started; never waits.
    pub fn poll(&mut self) -> Vec<Result<T, Failure<E>>> {
        let mut done = Vec::new();
        self.waiting.retain_mut(|promise| {
            if promise.is_waiting() {
                return true;
            }
            done.extend(promise.take());
            false
        });
        done
    }

    /// How many wait for their answers.
    pub fn len(&self) -> usize {
        self.waiting.len()
    }

    /// Whether none waits.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

    fn answers(started: &mut Started<u8, Failed>) -> Vec<Option<u8>> {
        started.poll().into_iter().map(Result::ok).collect()
    }

    #[test]
    fn each_promise_is_answered_once_and_no_more_than_the_bound_wait() {
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let mut started: Started<u8, Failed> = Started::with_max(2);
        let (send, receive) = futures_channel::oneshot::channel::<u8>();
        started.start(|| Promise::spawn(&runtime, "one", async { Ok(1) })).expect("room");
        started
            .start(|| Promise::spawn(&runtime, "two", async move { receive.await.map_err(|e| Failed::new(e.to_string())) }))
            .expect("room");
        assert!(started.start(|| Promise::spawn(&runtime, "three", async { Ok(3) })).is_err(), "two wait already");
        manual.settle();
        assert_eq!(answers(&mut started), [Some(1)]);
        assert_eq!(started.len(), 1, "the second waits");
        send.send(2).expect("the promise waits");
        manual.settle();
        assert_eq!(answers(&mut started), [Some(2)]);
        assert!(started.poll().is_empty(), "each once");
        assert!(started.is_empty());
    }
}
