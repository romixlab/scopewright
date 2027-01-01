//! Whether a move of a session's store runs, a spill ([crate::spilling]) or a save ([crate::saving]), and the calls that wait
//! for it to end.

use core::future::poll_fn;
use core::task::{Poll, Waker};
use std::sync::Mutex;
use sw_api_types::LimitError;
use sw_session_api::{JOBS_MAX, SessionError};
use sw_session_host::lock::locked;
use wire_weaver::call::CallError;

/// What a spill answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Whether a move of a session's store runs, a spill or a save, and the calls that wait for it to end.
#[derive(Default)]
pub(crate) struct Moving {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    runs: bool,
    /// The calls that wait for it to end. For a spill: a save, the reads that spill first, the keeper,
    /// `session.project.spill`, a quit. For a save: a quit.
    waiters: Vec<Waker>,
}

/// Most calls that wait for a spill at once: each job of the session, a save or a read, and as many calls of the
/// keeper and of `session.project.spill`.
const WAITERS_MAX: usize = 2 * JOBS_MAX;

impl Moving {
    /// Claims the move; false while another one runs.
    pub(crate) fn claim(&self) -> bool {
        !core::mem::replace(&mut locked(&self.state).runs, true)
    }

    /// Ends the move claimed, and wakes the calls that wait for it.
    pub(crate) fn release(&self) {
        let waiters = {
            let mut state = locked(&self.state);
            state.runs = false;
            core::mem::take(&mut state.waiters)
        };
        waiters.into_iter().for_each(Waker::wake);
    }

    /// Ready once none runs.
    ///
    /// # Errors
    ///
    /// [SessionError::Limit] while [WAITERS_MAX] calls wait already.
    pub(crate) async fn ended(&self) -> Reply<()> {
        poll_fn(|cx| {
            let mut state = locked(&self.state);
            if !state.runs {
                return Poll::Ready(Ok(()));
            }
            if !state.waiters.iter().any(|held| held.will_wake(cx.waker())) {
                if state.waiters.len() >= WAITERS_MAX {
                    let max = u32::try_from(WAITERS_MAX).expect("WAITERS_MAX fits a u32");
                    return Poll::Ready(Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } })));
                }
                state.waiters.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}

/// The moves of a session's store.
#[derive(Default)]
pub(crate) struct Moves {
    /// A spill to disk.
    pub(crate) spill: Moving,
    /// A save of its project.
    pub(crate) save: Moving,
}
