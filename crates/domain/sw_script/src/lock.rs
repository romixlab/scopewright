//! Locks that a panic elsewhere does not poison for everyone.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// `mutex`, locked; what a panicking holder left is used as it is.
pub(crate) fn locked<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
