//! What the app told the process of a script to do, as its steps read it: without a word to the app.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use sw_script::Go;

/// Set by the thread that reads the app's messages, read by the script's at each look.
#[derive(Debug, Default)]
pub(crate) struct Flags {
    is_stopped: AtomicBool,
    /// Nothing goes on, `on_end` neither.
    is_over: AtomicBool,
    /// The `on_end` runs, which a stop does not end.
    is_ending: AtomicBool,
    is_held: AtomicBool,
    /// Held while [Self::is_held] changes, so that no change is missed by who waits.
    changing: Mutex<()>,
    changed: Condvar,
}

impl Flags {
    pub(crate) fn stop(&self) {
        self.change(|| self.is_stopped.store(true, Ordering::Release));
    }

    pub(crate) fn over(&self) {
        self.change(|| self.is_over.store(true, Ordering::Release));
    }

    pub(crate) fn hold(&self, is_held: bool) {
        self.change(|| self.is_held.store(is_held, Ordering::Release));
    }

    pub(crate) fn ending(&self) {
        self.is_ending.store(true, Ordering::Release);
    }

    fn change(&self, change: impl FnOnce()) {
        let changing = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        change();
        drop(changing);
        self.changed.notify_all();
    }

    /// Whether the script goes on; waits while it is held.
    pub(crate) fn go(&self) -> Go {
        if self.is_held.load(Ordering::Acquire) {
            let changing = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
            let is_held = |(): &mut ()| self.is_held.load(Ordering::Acquire) && !self.is_done();
            drop(self.changed.wait_while(changing, is_held).unwrap_or_else(PoisonError::into_inner));
        }
        if self.is_done() { Go::End } else { Go::On }
    }

    fn is_done(&self) -> bool {
        let is_stopped = self.is_stopped.load(Ordering::Acquire) && !self.is_ending.load(Ordering::Acquire);
        is_stopped || self.is_over.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn a_stop_leaves_the_end_its_time_and_over_does_not() {
        let flags = Flags::default();
        assert_eq!(flags.go(), Go::On);
        flags.stop();
        assert_eq!(flags.go(), Go::End);
        flags.ending();
        assert_eq!(flags.go(), Go::On, "its `on_end` runs");
        flags.over();
        assert_eq!(flags.go(), Go::End);
    }

    #[test]
    fn a_held_script_goes_on_when_let_go_and_ends_when_stopped() {
        for (then, go) in [((|flags| flags.hold(false)) as fn(&Flags), Go::On), (Flags::stop, Go::End)] {
            let flags = Arc::new(Flags::default());
            flags.hold(true);
            let held = Arc::clone(&flags);
            let waits = std::thread::spawn(move || held.go());
            std::thread::sleep(Duration::from_millis(20));
            assert!(!waits.is_finished(), "it is held");
            then(&flags);
            assert_eq!(waits.join().expect("no panic"), go);
        }
    }
}
