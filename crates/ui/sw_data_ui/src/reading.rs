//! Reads that may wait for a disk, off the frame.

use std::sync::Arc;
use sw_panels::Failed;
use sw_session_host::Tasks;
use ve_basics::calls::im_promise::{Promise, Runtime};

/// What the thread of a read is called.
const READ_TASK: &str = "sw-data-read";

/// Where the tiles of the page read: the promises of their window and the threads a read runs on. A clone is the same.
#[derive(Clone)]
pub struct Reader {
    runtime: Runtime,
    tasks: Arc<dyn Tasks>,
}

impl Reader {
    /// Reads on `tasks`, whose answers wake the window of `runtime`.
    pub fn new(runtime: Runtime, tasks: Arc<dyn Tasks>) -> Self {
        Self { runtime, tasks }
    }

    /// Runs `work`, called `name`, once on a thread of its own.
    pub(crate) fn once<T: Send + 'static>(
        &self,
        name: &'static str,
        work: impl FnOnce() -> Result<T, Failed> + Send + 'static,
    ) -> Promise<T, Failed> {
        let tasks = Arc::clone(&self.tasks);
        let run = async move {
            let answer = sw_session_host::host::blocking(&*tasks, READ_TASK, work).await;
            answer.map_err(|error| Failed::new(error.to_string()))?
        };
        Promise::spawn(&self.runtime, name, run)
    }
}

/// The work of a read; its error is a sentence for the person.
type Work<T> = Box<dyn FnOnce() -> Result<T, String> + Send>;

/// One thing a tile reads again and again, such as the points of its plot as it is zoomed: one read runs at a time, and
/// of those asked for meanwhile only the newest runs after it.
pub struct Reading<T> {
    reader: Reader,
    running: Option<Promise<T, Failed>>,
    next: Option<Work<T>>,
}

impl<T: Send + 'static> Reading<T> {
    /// Nothing read yet.
    pub fn new(reader: Reader) -> Self {
        Self { reader, running: None, next: None }
    }

    /// Runs `work` on a thread once the read running now has ended; it takes the place of one that still waits. What
    /// `work` needs to know again later, such as the range it read, belongs into its answer.
    pub fn ask(&mut self, work: impl FnOnce() -> Result<T, String> + Send + 'static) {
        self.next = Some(Box::new(work));
        self.start();
    }

    /// The answer of a read that ended since the last call, or why it failed. Never waits; call it once a frame. An
    /// answer older than the last [Self::ask] is given too, so a plot that is dragged moves on.
    pub fn poll(&mut self) -> Option<Result<T, String>> {
        let running = self.running.as_mut()?;
        if running.is_waiting() {
            return None;
        }
        let ended = self.running.take().and_then(|mut promise| promise.take());
        self.start();
        ended.map(|answer| answer.map_err(|failure| failure.to_string()))
    }

    /// Whether a read runs or waits: what is shown may be older than what was asked for.
    pub fn is_reading(&self) -> bool {
        self.running.is_some() || self.next.is_some()
    }

    fn start(&mut self) {
        if self.running.is_some() {
            return;
        }
        let Some(work) = self.next.take() else {
            return;
        };
        let tasks = Arc::clone(&self.reader.tasks);
        let read = async move {
            let answer = sw_session_host::host::blocking(&*tasks, READ_TASK, work).await;
            answer.map_err(|error| Failed::new(error.to_string()))?.map_err(Failed::new)
        };
        self.running = Some(Promise::spawn(&self.reader.runtime, "data.read", read));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_session_host::HeldTasks;
    use ve_basics::calls::im_promise::{Manual, Settings, Wake};

    fn reading() -> (Reading<u8>, Manual, Arc<HeldTasks>) {
        let held = Arc::new(HeldTasks::new(READ_TASK, Arc::new(sw_session_host::Threads)));
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        (Reading::new(Reader::new(runtime, Arc::clone(&held) as Arc<dyn Tasks>)), manual, held)
    }

    fn end(manual: &Manual, held: &HeldTasks) {
        manual.settle();
        futures_lite::future::block_on(held.take().expect("a read runs"));
        manual.settle();
    }

    #[test]
    fn one_read_runs_and_the_newest_asked_for_follows_it() {
        let (mut reading, manual, held) = reading();
        for number in 1..=4 {
            reading.ask(move || Ok(number));
        }
        assert_eq!(reading.poll(), None);
        end(&manual, &held);
        assert_eq!(reading.poll(), Some(Ok(1)));
        assert!(reading.is_reading());
        end(&manual, &held);
        assert_eq!(reading.poll(), Some(Ok(4)), "2 and 3 never ran");
        assert!(!reading.is_reading());
        assert!(!held.has_held());
        assert_eq!(reading.poll(), None, "each answer once");
    }

    #[test]
    fn a_read_that_fails_says_why_and_the_next_one_runs() {
        let (mut reading, manual, held) = reading();
        reading.ask(|| Err("row 7 can't be read".to_owned()));
        end(&manual, &held);
        let failed = reading.poll().expect("it ended").expect_err("it failed");
        assert!(failed.contains("row 7 can't be read"), "{failed}");
        reading.ask(|| Ok(8));
        end(&manual, &held);
        assert_eq!(reading.poll(), Some(Ok(8)));
    }
}
