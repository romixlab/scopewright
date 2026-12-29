//! Work on several files that a window waits for: what each came to, as it comes (DATA-15).

use crate::running::Running;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_data::import::ImportError;
use ww_si::units::Item;
use ww_si::{Count, Index, Ppm};

/// What the work and the one who waits for it share. Each change of it is one step, so a poisoned one is whole.
#[derive(Debug)]
pub(crate) struct Shared<T>(Mutex<Came<T>>);

#[derive(Debug)]
struct Came<T> {
    /// What files came to since it was asked last.
    files: Vec<(Index<Item, u32>, T)>,
    /// The file that is worked on.
    now: Option<Index<Item, u32>>,
    steps: Count<Item, u32>,
}

impl<T> Shared<T> {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Came { files: Vec::new(), now: None, steps: Count::new(0) })))
    }

    fn lock(&self) -> MutexGuard<'_, Came<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The file `at` is worked on from now on.
    pub(crate) fn begins(&self, at: Index<Item, u32>) {
        self.lock().now = Some(at);
    }

    /// The file `at` came to `what`.
    pub(crate) fn came(&self, at: Index<Item, u32>, what: T) {
        self.lock().files.push((at, what));
    }

    /// One more step of undo was made.
    pub(crate) fn stepped(&self) {
        let mut came = self.lock();
        came.steps = came.steps.saturating_add(Count::new(1));
    }
}

/// Work on several files, one after the other, on a thread of its own. Dropped, it is asked to stop, unless it is an import.
#[derive(Debug)]
pub struct Several<T> {
    running: Running<Vec<String>>,
    shared: Arc<Shared<T>>,
}

/// What came of several files since it was asked last.
#[derive(Debug)]
pub struct Went<T> {
    /// What each file came to that is over by now, by its place. One the work never reached is not among them.
    pub files: Vec<(Index<Item, u32>, T)>,
    /// `Some` once, as all of it is over: well, stopped or failed.
    pub ended: Option<Result<(), ImportError>>,
}

impl<T> Several<T> {
    pub(crate) fn new(running: Running<Vec<String>>, shared: Arc<Shared<T>>) -> Self {
        Self { running, shared }
    }

    /// How far all of it is; `None` where that is not known.
    pub fn done(&self) -> Option<Ppm<u32>> {
        self.running.done()
    }

    /// The file that is worked on.
    pub fn now(&self) -> Option<Index<Item, u32>> {
        self.shared.lock().now
    }

    /// How many steps of undo an import made. It is one, unless so much was taken in that the store does not hold it in one.
    pub fn steps(&self) -> Count<Item, u32> {
        self.shared.lock().steps
    }

    /// Asks it to stop. What files came to before is kept.
    pub fn stop(&self) {
        self.running.stop();
    }

    /// What came since the last call. Never waits.
    pub fn poll(&mut self) -> Went<T> {
        // the end first: what files came to was there before it
        let ended = self.running.poll().map(|ended| ended.map(|_paths| ()));
        Went { files: std::mem::take(&mut self.shared.lock().files), ended }
    }
}
