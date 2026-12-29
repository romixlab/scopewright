//! A program whose end is told, for whoever must never wait for it.

use crate::end::End;
use crate::group::Group;
use crate::running::Running;
use core::task::{Context, Poll, Waker};
use core::time::Duration;
use eventfull_module_host::OwnEnd;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use ww_si::Millis;

/// A program that runs, held by any number of clones. The last one dropped ends the program and all it started.
///
/// A thread waits for the end of the program, so no call here but [wait_end](Self::wait_end) waits. As [OwnEnd] it is the
/// process of a module whose link the app has.
#[derive(Clone, Debug)]
pub struct Program(Arc<Held>);

/// Ends the program once nobody holds it.
#[derive(Debug)]
struct Held {
    group: Arc<Group>,
    told: Arc<Told>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.group.kill();
    }
}

/// How the program ended, once it did.
#[derive(Debug, Default)]
struct Told {
    state: Mutex<State>,
    ended: Condvar,
}

#[derive(Debug, Default)]
struct State {
    end: Option<End>,
    /// Who asked last.
    waker: Option<Waker>,
}

impl Told {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tell(&self, end: End) {
        let waker = {
            let mut state = self.state();
            state.end = Some(end);
            state.waker.take()
        };
        self.ended.notify_all();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl Program {
    /// `running`, with a thread that waits for its end.
    ///
    /// # Errors
    ///
    /// The system gives no thread. The program is ended then.
    pub fn new(running: Running) -> io::Result<Self> {
        let told = Arc::<Told>::default();
        let held = Held { group: running.group(), told: Arc::clone(&told) };
        let waits = move || told.tell(running.wait());
        std::thread::Builder::new().name("process-end".to_owned()).spawn(waits)?;
        Ok(Self(Arc::new(held)))
    }

    /// Ends the program and all it started, without waiting. After its end it does nothing: another program that got its number
    /// is never reached.
    pub fn kill(&self) {
        self.0.group.kill();
    }

    /// Waits until the program is gone, `max` at most. `None`: it still runs.
    pub fn wait_end(&self, max: Millis<u32>) -> Option<End> {
        let told = &self.0.told;
        let waited = told.ended.wait_timeout_while(told.state(), Duration::from(max), |state| state.end.is_none());
        waited.unwrap_or_else(PoisonError::into_inner).0.end.clone()
    }

    /// Why the program is gone, once it is; it wakes whoever asked last.
    pub fn poll_end(&self, cx: &mut Context<'_>) -> Poll<End> {
        let mut state = self.0.told.state();
        if let Some(end) = &state.end {
            return Poll::Ready(end.clone());
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl OwnEnd for Program {
    fn poll_ended(&self, cx: &mut Context<'_>) -> Poll<String> {
        self.poll_end(cx).map(|end| end.death.to_string())
    }

    fn kill(&self) {
        Self::kill(self);
    }
}
