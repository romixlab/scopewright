//! The one way to the state that threads share: of a port, and of the list of ports.

use std::sync::{Mutex, MutexGuard};

/// What `mutex` holds.
///
/// # Panics
///
/// After a panic of another thread that held it.
pub(crate) fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the state of serial ports was held poisoned it")
}
