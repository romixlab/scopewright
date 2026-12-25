//! The one way the session takes a lock.

use std::sync::{Mutex, MutexGuard};

/// The state behind `mutex`; a panic while another holder had it poisoned it, and this one panics too.
///
/// # Panics
///
/// When a panic while another holder had it poisoned it.
pub fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the state was held poisoned it")
}
