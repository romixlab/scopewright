//! The one way into the locks of a mix.

use std::sync::{Mutex, MutexGuard};

/// What `mutex` holds.
pub(crate) fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a mix never panics while it holds its state")
}
