//! A fake of [Tasks] for UI tests: it counts the work that ends by itself, so a harness waits for it each frame.

use crate::saving::TASK as SAVE_TASK;
use crate::spilling::TASK as SPILL_TASK;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use sw_session_host::{Tasks, Threads};
use sw_sound_commands::READ_TASK;
use wire_weaver::call::BoxFuture;

/// Background work on threads, whose pieces that end by themselves a test waits for with [Self::settle]: the disk
/// work, a save, a spill, a file's read and an analysis. An analysis of a run still written ends with that run, so a
/// test settles it only after the stop. A recording or a follower runs as long as its session and is not counted.
///
/// A harness that settles its calls, then this, then its calls again until nothing runs, sees each piece answered by
/// the next frame, however slow the machine's disk or scheduler.
#[derive(Default)]
pub struct SettledTasks {
    running: Arc<Running>,
}

/// How many counted pieces run, and the signal of their end.
#[derive(Default)]
struct Running {
    pieces: Mutex<usize>,
    ended: Condvar,
}

/// One counted piece while it runs; dropped when the piece ends, also by a panic or a work never polled.
struct Piece(Arc<Running>);

impl Piece {
    fn start(running: &Arc<Running>) -> Self {
        *running.pieces.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        Self(Arc::clone(running))
    }
}

impl Drop for Piece {
    fn drop(&mut self) {
        let mut pieces = self.0.pieces.lock().unwrap_or_else(PoisonError::into_inner);
        *pieces -= 1;
        if *pieces == 0 {
            self.0.ended.notify_all();
        }
    }
}

impl SettledTasks {
    /// Background work on [Threads], none of it running.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a counted piece runs.
    #[must_use]
    pub fn busy(&self) -> bool {
        *self.running.pieces.lock().unwrap_or_else(PoisonError::into_inner) > 0
    }

    /// Waits until no counted piece runs.
    pub fn settle(&self) {
        let pieces = self.running.pieces.lock().unwrap_or_else(PoisonError::into_inner);
        drop(self.running.ended.wait_while(pieces, |pieces| *pieces > 0).unwrap_or_else(PoisonError::into_inner));
    }
}

/// Whether the spawned work named `name` ends by itself.
fn ends_by_itself(name: &str) -> bool {
    [SAVE_TASK, SPILL_TASK, READ_TASK].contains(&name) || sw_jobs::ANALYSIS_TASKS.contains(&name)
}

impl Tasks for SettledTasks {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        if !ends_by_itself(name) {
            return Threads.spawn(name, work);
        }
        let piece = Piece::start(&self.running);
        Threads.spawn(
            name,
            Box::pin(async move {
                let _piece = piece;
                work.await;
            }),
        )
    }

    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        let piece = Piece::start(&self.running);
        Threads.blocking(
            name,
            Box::new(move || {
                let _piece = piece;
                work();
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;

    #[test]
    fn settle_waits_for_the_disk_work_and_a_save() {
        let tasks = SettledTasks::new();
        let (go, gate) = sync_channel::<()>(0);
        let (done, finished) = sync_channel(2);
        let disk = done.clone();
        let work = Box::new(move || {
            gate.recv().expect("the test opens the gate");
            disk.send("disk").expect("the test waits");
        });
        tasks.blocking(crate::session::OPEN_TASK, work).expect("the work starts");
        tasks
            .spawn(SAVE_TASK, Box::pin(async move { done.send("save").expect("the test waits") }))
            .expect("the save starts");
        assert!(tasks.busy(), "the disk work waits at its gate");
        go.send(()).expect("the work waits");
        tasks.settle();
        assert!(!tasks.busy(), "settled");
        let mut ended: Vec<_> = finished.try_iter().collect();
        ended.sort_unstable();
        assert_eq!(ended, ["disk", "save"], "both ended before settle returned");
    }

    #[test]
    fn a_follower_is_not_waited_for() {
        let tasks = SettledTasks::new();
        let (stop, stopped) = futures_channel::oneshot::channel::<()>();
        let follower = Box::pin(async move {
            stopped.await.ok();
        });
        tasks.spawn("sw-session-follower", follower).expect("the follower starts");
        assert!(!tasks.busy(), "a follower runs as long as its session");
        tasks.settle();
        drop(stop);
    }

    #[test]
    fn a_panicking_piece_still_ends() {
        let tasks = SettledTasks::new();
        tasks
            .blocking(crate::session::OPEN_TASK, Box::new(|| panic!("the disk work fails")))
            .expect("the work starts");
        tasks.settle();
        assert!(!tasks.busy(), "the panic ended the piece");
    }
}
