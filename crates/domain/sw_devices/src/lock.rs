//! The crate's one lock helper.

/// The state behind `mutex`, the crate's one lock helper; a panic while another holder had it poisoned it, and this one
/// panics too.
pub(crate) fn locked<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("a panic while a port's state was held poisoned it")
}
