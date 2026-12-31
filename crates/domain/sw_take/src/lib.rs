//! What every take on a thread of its own shares: a sound card's (DEV-19), a camera's (CAM-4) and the live traffic's (NET-8).
//!
//! A device blocks while it waits for data, so a take has a thread. [TakeThread] is that thread as its owner sees it: asked to
//! stop, and waited for. [keep] holds what the person must know of a take, and [longer] is the pause between two tries to open a
//! device that went (REC-19).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use sw_api_types::SessionSpan;

/// The time between two tries to open a device that went.
pub const TRY_AFTER: SessionSpan = SessionSpan::new(1_000_000_000);

/// Longest time between two tries of a device that opens and does not start: each try begins a run and drops it.
pub const TRY_AFTER_MAX: SessionSpan = SessionSpan::new(60_000_000_000);

/// The time to the next try after a device refused to start `pause` after the try before.
pub fn longer(pause: SessionSpan) -> SessionSpan {
    SessionSpan::new(pause.get().saturating_mul(2).min(TRY_AFTER_MAX.get()))
}

/// Keeps `item` in `kept`, the oldest going past `max`.
// spirit-level: allow(exact-units-plain-number) the length of a list
pub fn keep<T>(kept: &mut Vec<T>, item: T, max: usize) {
    if kept.len() >= max {
        kept.remove(0);
    }
    kept.push(item);
}

/// A take that runs, as its owner sees it: asked to stop, and waited for. Dropping it asks the take to stop and does not wait.
pub struct TakeStop {
    stop: Arc<AtomicBool>,
    /// Ends once the take dropped its [Asked].
    over: Mutex<Receiver<()>>,
}

/// What a take learns of its owner. Dropping it says that the take is over: a stop waits no longer.
pub struct Asked {
    stop: Arc<AtomicBool>,
    /// Its drop ends the wait of a stop.
    _over: SyncSender<()>,
}

/// A take and its owner, tied to each other.
pub fn tied() -> (TakeStop, Asked) {
    let stop = Arc::new(AtomicBool::new(false));
    let (told, over) = sync_channel(0);
    let asked = Asked { stop: Arc::clone(&stop), _over: told };
    (TakeStop { stop, over: Mutex::new(over) }, asked)
}

impl Asked {
    /// Whether the take was asked to stop.
    pub fn to_stop(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

impl TakeStop {
    /// Asks the take to stop, and does not wait.
    pub fn ask_stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    /// Asks the take to stop and waits until it says that it is over, at most `max`: it goes on by itself then.
    pub fn stop_within(self, max: Duration) {
        self.ask_stop();
        let over = self.over.lock().unwrap_or_else(PoisonError::into_inner);
        // nothing is ever sent: it ends as the take does, or the time is over
        over.recv_timeout(max).ok();
    }
}

impl Drop for TakeStop {
    fn drop(&mut self) {
        self.ask_stop();
    }
}

/// The thread of a take. Dropping it asks the take to stop and does not wait.
pub struct TakeThread {
    stop: TakeStop,
    thread: JoinHandle<()>,
}

impl TakeThread {
    /// Runs `take` on a thread called `name`.
    ///
    /// # Errors
    ///
    /// No thread is left, or the platform has none.
    pub fn begin(name: &str, take: impl FnOnce(Asked) + Send + 'static) -> std::io::Result<Self> {
        let (stop, asked) = tied();
        let thread = std::thread::Builder::new().name(name.to_owned()).spawn(move || take(asked))?;
        Ok(Self { stop, thread })
    }

    /// Asks the take to stop, and does not wait.
    pub fn ask_stop(&self) {
        self.stop.ask_stop();
    }

    /// Asks the take to stop and waits until its thread ended.
    ///
    /// # Errors
    ///
    /// What the thread panicked with.
    pub fn join(self) -> std::thread::Result<()> {
        self.stop.ask_stop();
        self.thread.join()
    }

    /// As [TakeStop::stop_within].
    pub fn stop_within(self, max: Duration) {
        self.stop.stop_within(max);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_that_refuses_to_start_is_tried_ever_less_often() {
        let tries = core::iter::successors(Some(TRY_AFTER), |pause| Some(longer(*pause)));
        let seconds: Vec<_> = tries.take(9).map(|pause| pause.get() / 1_000_000_000).collect();
        assert_eq!(seconds, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
    }

    #[test]
    fn the_oldest_goes_past_the_most_kept() {
        let mut kept = Vec::new();
        for item in 0..5 {
            keep(&mut kept, item, 3);
        }
        assert_eq!(kept, [2, 3, 4]);
    }

    #[test]
    fn a_take_ends_as_it_is_asked_and_its_owner_waits_for_it() {
        let ended = Arc::new(AtomicBool::new(false));
        let told = Arc::clone(&ended);
        let take = TakeThread::begin("test-take", move |asked| {
            while !asked.to_stop() {
                std::thread::yield_now();
            }
            told.store(true, Ordering::Release);
        });
        take.expect("a thread").join().expect("it ends well");
        assert!(ended.load(Ordering::Acquire), "the owner waited");
    }

    #[test]
    fn a_stop_waits_for_the_word_that_the_take_is_over_and_not_for_its_thread() {
        let (go, wait) = sync_channel::<()>(0);
        let take = TakeThread::begin("test-take", move |asked| {
            drop(asked);
            // until the test ends
            wait.recv().ok();
        });
        take.expect("a thread").stop_within(Duration::from_secs(3_600));
        drop(go);
    }

    #[test]
    fn a_take_whose_owner_is_gone_is_asked_to_stop() {
        let (told, ended) = sync_channel::<()>(1);
        let take = TakeThread::begin("test-take", move |asked| {
            while !asked.to_stop() {
                std::thread::yield_now();
            }
            told.send(()).ok();
        });
        drop(take.expect("a thread"));
        ended.recv().expect("it ended by itself");
    }
}
