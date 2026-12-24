//! A fake of [Tasks] for tests: it holds the work of one name until the test runs it, step by step.

use crate::Tasks;
use std::sync::{Arc, Mutex};
use wire_weaver::call::BoxFuture;

/// Background work whose pieces named [Self::new]'s `name`, spawned or blocking, wait until the test takes them; the
/// rest runs on `rest`.
// spirit-level: allow(dead-pub) a fake for the tests of the crates above, which the lint does not count
pub struct HeldTasks {
    name: &'static str,
    rest: Arc<dyn Tasks>,
    held: Mutex<Vec<BoxFuture<'static, ()>>>,
}

impl HeldTasks {
    /// Holds the work named `name`, such as `sw_commands::SAVE_TASK` or the disk work of
    /// `sw_commands::OPEN_TASK`, and hands the rest to `rest`.
    pub fn new(name: &'static str, rest: Arc<dyn Tasks>) -> Self {
        Self { name, rest, held: Mutex::default() }
    }

    /// Whether a piece is held.
    ///
    /// # Panics
    ///
    /// When a panic while a piece was held poisoned the list.
    pub fn has_held(&self) -> bool {
        !self.held.lock().expect("a panic while the held work was taken poisoned it").is_empty()
    }

    /// The piece held last, to be polled by the test; `None` while none is held.
    ///
    /// # Panics
    ///
    /// When a panic while a piece was held poisoned the list.
    pub fn take(&self) -> Option<BoxFuture<'static, ()>> {
        self.held.lock().expect("a panic while the held work was taken poisoned it").pop()
    }
}

impl Tasks for HeldTasks {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        if name != self.name {
            return self.rest.spawn(name, work);
        }
        self.held.lock().expect("a panic while the held work was taken poisoned it").push(work);
        Ok(())
    }
    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        if name != self.name {
            return self.rest.blocking(name, work);
        }
        let work: BoxFuture<'static, ()> = Box::pin(async move { work() });
        self.held.lock().expect("a panic while the held work was taken poisoned it").push(work);
        Ok(())
    }
}
