//! A fake of [Tasks] for tests: it holds the work of one name until the test runs it, step by step.

use crate::Tasks;
use std::sync::{Arc, Mutex};
use wire_weaver::call::BoxFuture;

/// Background work whose pieces named [Self::new]'s `name` wait until the test takes them; the rest runs on `rest`.
pub struct HeldTasks {
    name: &'static str,
    rest: Arc<dyn Tasks>,
    held: Mutex<Vec<BoxFuture<'static, ()>>>,
}

impl HeldTasks {
    /// Holds the work named `name`, such as [SAVE_TASK](crate::SAVE_TASK), and hands the rest to `rest`.
    pub fn new(name: &'static str, rest: Arc<dyn Tasks>) -> Self {
        Self { name, rest, held: Mutex::default() }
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
}
