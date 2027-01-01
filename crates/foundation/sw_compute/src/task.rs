//! An async job on the pool: each time it is woken, it waits in line for one turn.

use crate::Work;
use crate::pool::{Job, Shared, locked};
use core::task::{Context, Waker};
use std::sync::{Arc, Mutex, Weak};
use std::task::Wake;

/// Where a job is between two turns.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// It waits to be woken.
    Waits,
    /// It is in line.
    InLine,
    /// It has its turn.
    Runs,
    /// It was woken during its turn.
    Woken,
    Over,
}

/// An async job.
pub(crate) struct Task {
    shared: Weak<Shared>,
    phase: Mutex<Phase>,
    /// Out of here during a turn, and once it ended.
    work: Mutex<Option<Work>>,
}

impl Task {
    /// `work`, to be put in line of `shared` next.
    pub(crate) fn new(shared: &Arc<Shared>, work: Work) -> Arc<Self> {
        Arc::new(Self {
            shared: Arc::downgrade(shared),
            phase: Mutex::new(Phase::InLine),
            work: Mutex::new(Some(work)),
        })
    }

    /// Runs it until it waits, on the calling thread.
    ///
    /// # Panics
    ///
    /// When its work does.
    pub(crate) fn turn(self: Arc<Self>) {
        let Some(mut work) = locked(&self.work).take() else { return };
        *locked(&self.phase) = Phase::Runs;
        let waker = Waker::from(Arc::clone(&self));
        // one that panics takes its work with it: woken later, it has nothing to run
        if work.as_mut().poll(&mut Context::from_waker(&waker)).is_ready() {
            *locked(&self.phase) = Phase::Over;
            return;
        }
        *locked(&self.work) = Some(work);
        let is_woken = {
            let mut phase = locked(&self.phase);
            let is_woken = *phase == Phase::Woken;
            *phase = if is_woken { Phase::InLine } else { Phase::Waits };
            is_woken
        };
        if is_woken {
            self.line_up();
        }
    }

    /// Puts it at the end of the line; a pool that is gone runs it no more.
    fn line_up(self: Arc<Self>) {
        if let Some(shared) = self.shared.upgrade() {
            shared.line_up(Job::Task(self));
        }
    }
}

impl Wake for Task {
    fn wake(self: Arc<Self>) {
        let is_due = {
            let mut phase = locked(&self.phase);
            let was = *phase;
            *phase = match was {
                Phase::Waits => Phase::InLine,
                Phase::Runs => Phase::Woken,
                as_it_is => as_it_is,
            };
            was == Phase::Waits
        };
        if is_due {
            self.line_up();
        }
    }
}
